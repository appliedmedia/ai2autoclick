// registry.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! One queue serializes append, observer fan-out, then handler delivery.
//! Reentrant emissions enqueue behind the current entry; callbacks never hold queue locks.
//!
//! ```
//! use ai2autoclick_backend::contract::{
//!     Clicking, Empty, RegistryBuilder, StartupError, Status,
//! };
//! let mut builder = RegistryBuilder::default();
//! builder.on::<Clicking::Session::Query::Begin>(|_, events| {
//!     events.emit::<Clicking::Session::Snapshot::Update>(Status::off());
//!     Ok(())
//! })?;
//! let bus = builder.build()?;
//! bus.observe_action::<Clicking::Session::Snapshot::Update>(|snapshot, _| {
//!     assert_eq!(snapshot.is_on, Some(false));
//! });
//! bus.emit::<Clicking::Session::Query::Begin>(Empty {});
//! # Ok::<(), StartupError>(())
//! ```

use super::{
    ActionJournal, Clicking, Empty, EntityId, Error, Fault, IdGeneration, LOG_MEMORY_LIMIT, Log,
    LogLocation, LogSnapshot, OwnerControl, is_valid_moment,
};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Map, Value};
use std::{
    any::{TypeId, type_name},
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    marker::PhantomData,
    num::NonZeroU64,
    path::Path,
    sync::{Arc, Condvar, Mutex, Weak},
    thread,
};

pub(super) mod sealed {
    pub trait Sealed {}
}

/// Closed semantic action identity. Route keys remain private to this framework module.
pub trait Action: sealed::Sealed + Send + Sync + 'static {
    /// Canonical typed KV payload.
    type Payload: Clone + DeserializeOwned + Serialize + Send + Sync + 'static;
    /// Commands require a registered handler; events may be observation-only.
    const COMMAND: bool;
}

pub(super) fn route<A: Action>() -> String {
    let path = type_name::<A>();
    let (_, hierarchy) = path
        .split_once("::contract::")
        .expect("sealed action must belong to the contract hierarchy");
    let parts: Vec<_> = hierarchy.split("::").collect();
    debug_assert_eq!(parts.len(), 4);
    debug_assert!(is_valid_moment(parts[3]));
    hierarchy.replace("::", ":")
}

/// The single serializable KV wire shape. Routing and correlation are framework-owned.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(transparent)]
pub struct KvEnvelope(Map<String, Value>);

impl KvEnvelope {
    /// Validate stored wire metadata without admitting or redispatching historical work.
    pub fn validate_history(&self) -> Result<(), Fault> {
        self.prefix().map(|_| ())
    }

    /// Validate negotiated live work, requiring a 4-segment `Area:Thing:Operation:Moment` prefix.
    pub fn validate_current(&self) -> Result<(), Fault> {
        let prefix = self.prefix()?;
        self.require_current()?;
        let parts: Vec<_> = prefix.split(':').collect();
        if parts.len() != 4 || !is_valid_moment(parts[3]) {
            return Err(Fault::new(
                "invalid_genus_form",
                "Action genus must be 4-segment Area:Thing:Operation:Moment.",
                true,
            ));
        }
        if parts[0] == "Error" && parts[3] != "Raise" {
            return Err(Fault::new(
                "invalid_error_genus",
                "Error actions must use the Raise moment leaf.",
                true,
            ));
        }
        Ok(())
    }

    /// Extract an opaque request token without exposing any route component.
    pub fn correlation(&self) -> Result<CorrelationId, Fault> {
        self.prefix()?;
        let value = self.0["_genus"].as_str().expect("validated above");
        let parts: Vec<_> = value.rsplitn(5, ':').collect();
        Ok(CorrelationId {
            subject: EntityId::try_from(parts[3].to_owned()).expect("validated above"),
            build_id: parts[2].parse().expect("validated above"),
            action: parts[1].parse().expect("validated above"),
            root: self.root()?,
        })
    }

    /// Decode only a named typed action, without exposing routing keys to consumers.
    pub fn payload<A: Action>(&self) -> Result<Option<A::Payload>, Fault> {
        if self.prefix()? != route::<A>() {
            return Ok(None);
        }
        let mut payload = self.0.clone();
        payload.remove("_genus");
        payload.remove("_root");
        serde_json::from_value(Value::Object(payload))
            .map(Some)
            .map_err(|_| {
                Fault::new(
                    "invalid_payload",
                    "Action payload does not match its contract.",
                    true,
                )
            })
    }

    fn prefix(&self) -> Result<&str, Fault> {
        let value = self
            .0
            .get("_genus")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                Fault::new("invalid_envelope", "Action correlation is missing.", true)
            })?;
        let mut parts = value.rsplitn(5, ':');
        let instance = parts.next().and_then(|v| v.parse::<u64>().ok());
        let action = parts.next().and_then(|v| v.parse::<u32>().ok());
        let build_id = parts.next().and_then(|v| v.parse::<u32>().ok());
        let subject = parts
            .next()
            .and_then(|v| EntityId::try_from(v.to_owned()).ok());
        let prefix = parts.next();
        let root = self.root()?;
        match (prefix, subject, build_id, action, instance) {
            (Some(prefix), Some(_), Some(30000..=39999), Some(20001..=99999), Some(10001..))
                if instance != Some(u64::MAX)
                    && if root.is_some() {
                        prefix.split(':').count() == 4
                    } else {
                        (3..=4).contains(&prefix.split(':').count())
                    } =>
            {
                Ok(prefix)
            }
            _ => Err(Fault::new(
                "invalid_envelope",
                "Action correlation is malformed.",
                true,
            )),
        }
    }

    fn root(&self) -> Result<Option<NonZeroU64>, Fault> {
        self.0
            .get("_root")
            .map(|value| {
                value.as_u64().and_then(NonZeroU64::new).ok_or_else(|| {
                    Fault::new(
                        "invalid_envelope",
                        "Action root ordinal is malformed.",
                        true,
                    )
                })
            })
            .transpose()
    }

    fn require_current(&self) -> Result<(), Fault> {
        if self.root()?.is_none() {
            return Err(Fault::new(
                "invalid_envelope",
                "Legacy correlation is readable history, not current work.",
                true,
            ));
        }
        Ok(())
    }

    fn make<A: Action>(payload: &A::Payload, chain: &Chain) -> Result<Self, Fault> {
        let Value::Object(mut map) = serde_json::to_value(payload)
            .map_err(|_| Fault::new("invalid_payload", "Cannot encode action payload.", true))?
        else {
            return Err(Fault::new(
                "invalid_payload",
                "Action payload must be a KV object.",
                true,
            ));
        };
        map.insert(
            "_genus".into(),
            Value::String(format!(
                "{}:{}:{}:{}:{}",
                route::<A>(),
                chain.subject,
                chain.build_id,
                chain.action,
                chain.instance,
            )),
        );
        if let Some(root) = chain.root {
            map.insert("_root".into(), Value::from(root.get()));
        }
        Ok(Self(map))
    }
}

/// Formats readable metadata and assigns each subject a stable number for this run.
#[derive(Default)]
pub struct ReadableLogFormatter {
    registries: HashMap<EntityId, usize>,
}

impl ReadableLogFormatter {
    /// Format one line in append order without reading any action payload fields.
    pub fn line(&mut self, sequence: u64, envelope: &KvEnvelope) -> Result<String, Fault> {
        let id = envelope.correlation()?;
        let next = self.registries.len() + 1;
        let registry = self.registries.entry(id.subject).or_insert(next);
        let genus = envelope.0["_genus"].as_str().expect("validated genus");
        let instance = genus.rsplit(':').next().expect("validated instance");
        let prefix = envelope.prefix()?;
        Ok(match id.root {
            Some(root) => format!(
                "{sequence}  {prefix}  [registry {registry}, root {root}, build {}, action {}, instance {instance}]\n",
                id.build_id, id.action
            ),
            None => format!(
                "{sequence}  legacy {prefix}  [registry {registry}, build {}, legacy action {}, instance {instance}]\n",
                id.build_id, id.action
            ),
        })
    }
}

/// Native/FFI observer. Outcomes are delivered here, never returned from emit.
pub trait ObservationSink: Send + Sync {
    /// Fold/render a logged envelope; do not throw or perform blocking UI work.
    fn observed(&self, envelope: KvEnvelope);
}

/// Opaque lifetime/root identity shared by every continuation; never a route.
#[derive(Clone, Debug, Deserialize, Eq, Hash, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CorrelationId {
    subject: EntityId,
    build_id: u32,
    action: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    root: Option<NonZeroU64>,
}

/// Prepared metadata allows interest registration before an intent is emitted.
pub struct PreparedAction<A: Action> {
    payload: A::Payload,
    chain: Chain,
    identity: PhantomData<A>,
}

impl<A: Action> PreparedAction<A> {
    /// Obtain the future request token before registering the result observer.
    pub fn correlation(&self) -> CorrelationId {
        CorrelationId {
            subject: self.chain.subject.clone(),
            build_id: self.chain.build_id,
            action: self.chain.action,
            root: self.chain.root,
        }
    }
}

/// Explicit startup failure before an operational bus exists.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct StartupError(pub String);

impl std::fmt::Display for StartupError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.0.fmt(f)
    }
}

impl std::error::Error for StartupError {}

#[derive(Clone)]
struct Chain {
    subject: EntityId,
    build_id: u32,
    action: u32,
    root: Option<NonZeroU64>,
    instance: u64,
    next_instance: Arc<Mutex<u64>>,
}

impl Chain {
    fn continued(&self) -> Option<Self> {
        let mut next = self
            .next_instance
            .lock()
            .expect("Actions continuation poisoned");
        *next = next.checked_add(1).filter(|next| *next < u64::MAX)?;
        Some(Self {
            instance: *next,
            ..self.clone()
        })
    }
}

type Listener = Arc<dyn Fn(&KvEnvelope, &Emitter) -> Result<(), Fault> + Send + Sync>;

struct Registration {
    identity: TypeId,
    listener: Listener,
}

/// Build all required handlers before admitting commands; no service locator is exposed.
#[derive(Default)]
pub struct RegistryBuilder {
    handlers: HashMap<String, Registration>,
    required: HashSet<TypeId>,
    journal: Option<Arc<dyn ActionJournal>>,
    build_id: Option<u32>,
}

#[derive(Default)]
struct DispatchState {
    ready: Option<Registry>,
    stopping: bool,
}

#[derive(Default)]
struct DispatchSignal {
    state: Mutex<DispatchState>,
    changed: Condvar,
}

fn persistent_dispatch(signal: Arc<DispatchSignal>) {
    loop {
        let mut state = signal.state.lock().expect("dispatch signal poisoned");
        while state.ready.is_none() && !state.stopping {
            state = signal
                .changed
                .wait(state)
                .expect("dispatch signal poisoned");
        }
        if state.stopping {
            return;
        }
        let registry = state
            .ready
            .take()
            .expect("ready dispatch owns its pending work");
        drop(state);
        registry.drain();
    }
}

impl RegistryBuilder {
    /// Configure the first append observer; absent means an explicitly ephemeral host/test bus.
    pub fn journal(&mut self, journal: Arc<dyn ActionJournal>) {
        self.journal = Some(journal);
    }

    /// Configure the `P:ID:genus_form` daily build identifier (`30000..=39999`, default `30000`).
    pub fn build_id(&mut self, build_id: u32) {
        self.build_id = Some(build_id.clamp(30000, 39999));
    }

    /// Require a typed collaborator at build time.
    pub fn require<A: Action>(&mut self) {
        self.required.insert(TypeId::of::<A>());
    }

    /// Register exactly one handler for a typed action.
    pub fn on<A: Action>(
        &mut self,
        handler: impl Fn(A::Payload, &Emitter) -> Result<(), Fault> + Send + Sync + 'static,
    ) -> Result<(), StartupError> {
        if self.handlers.contains_key(&route::<A>()) {
            return Err(StartupError("duplicate typed action registration".into()));
        }
        self.handlers.insert(
            route::<A>(),
            Registration {
                identity: TypeId::of::<A>(),
                listener: Arc::new(move |envelope, emitter| {
                    let payload = envelope.payload::<A>()?.ok_or_else(|| {
                        Fault::new(
                            "wrong_action",
                            "Registered action identity mismatch.",
                            false,
                        )
                    })?;
                    handler(payload, emitter)
                }),
            },
        );
        Ok(())
    }

    /// Reject missing required handlers before the runtime can emit any commands.
    pub fn build(mut self) -> Result<Registry, StartupError> {
        self.on::<Log::History::Query::Begin>(|_, events| {
            let view = events.log_snapshot();
            events.emit::<Log::History::Snapshot::Update>(view);
            Ok(())
        })?;
        self.on::<Log::History::Locate::Begin>(|_, events| {
            let filename = events.log_snapshot().readable.and_then(|file| {
                Path::new(&file.path)
                    .file_name()?
                    .to_str()
                    .map(str::to_owned)
            });
            events.emit::<Log::History::Location::Update>(LogLocation { filename });
            Ok(())
        })?;
        let registered: HashSet<_> = self.handlers.values().map(|v| v.identity).collect();
        if !self.required.is_subset(&registered) {
            return Err(StartupError(
                "required typed action handler is missing".into(),
            ));
        }
        let subject = IdGeneration::next_id::<Log::History::Query::Begin>(&Empty {})
            .map_err(|fault| StartupError(fault.message))?;
        let history = match &self.journal {
            Some(journal) => journal.history().map_err(|fault| {
                StartupError(format!("{}: {}", fault.fault_code, fault.message))
            })?,
            None => Default::default(),
        };
        if history.entries.len() > LOG_MEMORY_LIMIT
            || history
                .entries
                .windows(2)
                .any(|entries| entries[0].sequence.checked_add(1) != Some(entries[1].sequence))
            || history
                .entries
                .last()
                .is_some_and(|last| last.sequence.checked_add(1) != Some(history.next_sequence))
            || (history.entries.is_empty() && history.next_sequence != 0)
        {
            return Err(StartupError(
                "journal_history: invalid bounded history sequence".into(),
            ));
        }
        for entry in &history.entries {
            entry
                .envelope
                .validate_history()
                .map_err(|fault| StartupError(fault.message))?;
        }
        let dispatch = self
            .journal
            .as_ref()
            .map(|_| Arc::new(DispatchSignal::default()));
        let build_id = self.build_id.unwrap_or(30000);
        let registry = Registry(Arc::new(Mutex::new(Inner {
            handlers: self.handlers,
            observers: BTreeMap::new(),
            next_observer: 0,
            queue: VecDeque::new(),
            next_sequence: history.next_sequence,
            journal: self.journal,
            journal_fault: None,
            dispatch: dispatch.clone(),
            counters: HashMap::new(),
            subject: subject.clone(),
            build_id,
            next_root: 1,
            draining: false,
            error_chain: Chain {
                subject,
                build_id,
                action: 20001,
                root: NonZeroU64::new(1),
                instance: 10001,
                next_instance: Arc::new(Mutex::new(10001)),
            },
        })));
        if let Some(signal) = dispatch {
            thread::Builder::new()
                .name("autoclick-actions".into())
                .spawn(move || persistent_dispatch(signal))
                .map_err(|error| StartupError(error.to_string()))?;
        }
        Ok(registry)
    }
}

struct Inner {
    handlers: HashMap<String, Registration>,
    observers: BTreeMap<u64, Listener>,
    next_observer: u64,
    queue: VecDeque<(KvEnvelope, Chain, bool)>,
    next_sequence: u64,
    journal: Option<Arc<dyn ActionJournal>>,
    journal_fault: Option<Fault>,
    dispatch: Option<Arc<DispatchSignal>>,
    counters: HashMap<String, u32>,
    subject: EntityId,
    build_id: u32,
    next_root: u64,
    draining: bool,
    error_chain: Chain,
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Some(signal) = &self.dispatch {
            let mut state = signal.state.lock().expect("dispatch signal poisoned");
            state.stopping = true;
            signal.changed.notify_one();
        }
    }
}

/// Cloneable emission/observation port; it exposes no runtime-state getter.
#[derive(Clone)]
pub struct Registry(Arc<Mutex<Inner>>);

/// Scoped observation; dropping it unregisters future peer callbacks.
pub struct Subscription {
    registry: Weak<Mutex<Inner>>,
    identity: u64,
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some(registry) = self.registry.upgrade() {
            registry
                .lock()
                .expect("Actions queue poisoned")
                .observers
                .remove(&self.identity);
        }
    }
}

impl Registry {
    fn add_observer(&self, listener: Listener) -> u64 {
        let mut inner = self.0.lock().expect("Actions queue poisoned");
        inner.next_observer += 1;
        let identity = inner.next_observer;
        inner.observers.insert(identity, listener);
        identity
    }

    /// Register a native/FFI sink before emitting its first command.
    pub fn observe(&self, sink: Arc<dyn ObservationSink>) {
        self.add_observer(Arc::new(move |envelope, _| {
            sink.observed(envelope.clone());
            Ok(())
        }));
    }

    /// Register a peer-lifetime observer instead of retaining one callback per connection.
    pub fn subscribe(&self, sink: Arc<dyn ObservationSink>) -> Subscription {
        let identity = self.add_observer(Arc::new(move |envelope, _| {
            sink.observed(envelope.clone());
            Ok(())
        }));
        Subscription {
            registry: Arc::downgrade(&self.0),
            identity,
        }
    }

    /// Observe typed payloads. Reentrant emissions use the same queued dispatch path.
    pub fn observe_action<A: Action>(
        &self,
        observer: impl Fn(A::Payload, &Emitter) + Send + Sync + 'static,
    ) {
        self.add_observer(Arc::new(move |envelope, emitter| {
            if let Some(payload) = envelope.payload::<A>()? {
                observer(payload, emitter);
            }
            Ok(())
        }));
    }

    /// Fire-and-forget typed dispatch; errors themselves enter the logged observe stream.
    pub fn emit<A: Action>(&self, payload: A::Payload) {
        if let Ok(prepared) = self.prepare::<A>(payload) {
            self.emit_prepared(prepared);
        }
    }

    /// Reserve correlation metadata only; errors dispatch before being returned.
    pub fn prepare<A: Action>(&self, payload: A::Payload) -> Result<PreparedAction<A>, Fault> {
        match self.root_chain::<A>() {
            Ok(chain) => Ok(PreparedAction {
                payload,
                chain,
                identity: PhantomData,
            }),
            Err(fault) => {
                self.root_fault(fault.clone());
                Err(fault)
            }
        }
    }

    /// Emit a prepared request after its result observer has been registered.
    pub fn emit_prepared<A: Action>(&self, prepared: PreparedAction<A>) {
        self.enqueue::<A>(prepared.payload, prepared.chain);
    }

    /// Encode an outbound IPC `OwnerControl` envelope directly without dispatching an unregistered local command.
    pub fn encode_control<C: OwnerControl>(
        &self,
        payload: C::Payload,
    ) -> Result<(CorrelationId, KvEnvelope), Fault> {
        let chain = self.root_chain::<C>()?;
        let correlation = CorrelationId {
            subject: chain.subject.clone(),
            build_id: chain.build_id,
            action: chain.action,
            root: chain.root,
        };
        let envelope = KvEnvelope::make::<C>(&payload, &chain)?;
        Ok((correlation, envelope))
    }

    /// Admit an external IPC `OwnerControl` envelope strictly against the 4 remote control types.
    ///
    /// Returns the admitted correlation token, or dispatches `Error::Ipc::Protocol::Raise` and returns `Err`.
    pub fn admit_ipc(&self, envelope: KvEnvelope) -> Result<CorrelationId, Fault> {
        match self.admit(envelope) {
            Ok(correlation) => Ok(correlation),
            Err(fault) => {
                self.ipc_fault(fault.clone());
                Err(fault)
            }
        }
    }

    fn admit(&self, envelope: KvEnvelope) -> Result<CorrelationId, Fault> {
        envelope.validate_current()?;
        let value = envelope.0["_genus"].as_str().expect("validated above");
        let parts: Vec<_> = value.rsplitn(5, ':').collect();
        let chain = Chain {
            subject: EntityId::try_from(parts[3].to_owned()).expect("validated above"),
            build_id: parts[2].parse().expect("validated above"),
            action: parts[1].parse().expect("validated above"),
            root: envelope.root()?,
            instance: parts[0].parse().expect("validated above"),
            next_instance: Arc::new(Mutex::new(parts[0].parse().expect("validated above"))),
        };
        let correlation = CorrelationId {
            subject: chain.subject.clone(),
            build_id: chain.build_id,
            action: chain.action,
            root: chain.root,
        };
        macro_rules! admit_control {
            ($action:ty) => {
                if let Some(payload) = envelope.payload::<$action>().map_err(|mut fault| {
                    fault.failed_genus = Some(value.to_owned());
                    fault
                })? {
                    self.enqueue::<$action>(payload, chain);
                    return Ok(correlation);
                }
            };
        }
        admit_control!(Clicking::Session::Start::Begin);
        admit_control!(Clicking::Session::Stop::Begin);
        admit_control!(Clicking::Session::Query::Begin);
        admit_control!(Clicking::Rate::Set::Begin);
        let mut fault = Fault::new(
            "inadmissible_action",
            "Local IPC accepts only OwnerControl actions (Query, Start, Stop, Rate::Set).",
            true,
        );
        if self
            .0
            .lock()
            .expect("Actions queue poisoned")
            .handlers
            .contains_key(envelope.prefix()?)
        {
            fault.failed_genus = Some(value.to_owned());
        }
        Err(fault)
    }

    fn root_chain<A: Action>(&self) -> Result<Chain, Fault> {
        let mut inner = self.0.lock().expect("Actions queue poisoned");
        let root = inner.next_root.checked_add(1).ok_or_else(|| {
            Fault::new(
                "root_id_exhausted",
                "Action root ordinal is exhausted.",
                false,
            )
        })?;
        let counter = inner.counters.entry(route::<A>()).or_insert(20000);
        if *counter == 99999 {
            return Err(Fault::new(
                "action_id_exhausted",
                "Action identity range is exhausted.",
                false,
            ));
        }
        *counter += 1;
        let action = *counter;
        inner.next_root = root;
        Ok(Chain {
            subject: inner.subject.clone(),
            build_id: inner.build_id,
            action,
            root: NonZeroU64::new(root),
            instance: 10001,
            next_instance: Arc::new(Mutex::new(10001)),
        })
    }

    fn ipc_fault(&self, fault: Fault) {
        let chain = {
            let inner = self.0.lock().expect("Actions queue poisoned");
            inner.error_chain.continued()
        };
        if let Some(chain) = chain {
            self.enqueue::<Error::Ipc::Protocol::Raise>(fault, chain);
        } else if let Ok(prepared) = self.root_chain::<Error::Ipc::Protocol::Raise>() {
            self.enqueue::<Error::Ipc::Protocol::Raise>(fault, prepared);
        }
    }

    fn root_fault(&self, fault: Fault) {
        let chain = {
            let inner = self.0.lock().expect("Actions queue poisoned");
            inner.error_chain.continued()
        };
        if let Some(chain) = chain {
            self.enqueue::<Error::Dispatch::Validation::Raise>(fault, chain);
        } else if let Ok(prepared) = self.root_chain::<Error::Dispatch::Validation::Raise>() {
            self.enqueue::<Error::Dispatch::Validation::Raise>(fault, prepared);
        } else {
            eprintln!(
                "Actions emergency and root error correlation exhausted: {}",
                fault.fault_code
            );
        }
    }

    fn enqueue<A: Action>(&self, payload: A::Payload, chain: Chain) {
        match KvEnvelope::make::<A>(&payload, &chain) {
            Ok(envelope) => {
                let mut inner = self.0.lock().expect("Actions queue poisoned");
                inner.queue.push_back((envelope, chain, A::COMMAND));
                if inner.draining {
                    return;
                }
                inner.draining = true;
                let dispatch = inner.dispatch.clone();
                drop(inner);
                if let Some(signal) = dispatch {
                    let mut state = signal.state.lock().expect("dispatch signal poisoned");
                    state.ready = Some(self.clone());
                    signal.changed.notify_one();
                } else {
                    self.drain();
                }
            }
            Err(fault) => self.root_fault(fault),
        }
    }

    fn drain(&self) {
        loop {
            let (envelope, chain, command, sequence, journal, prior_fault) = {
                let mut inner = self.0.lock().expect("Actions queue poisoned");
                let Some((envelope, chain, command)) = inner.queue.pop_front() else {
                    inner.draining = false;
                    return;
                };
                let sequence = inner.next_sequence;
                inner.next_sequence = sequence.checked_add(1).expect("journal sequence exhausted");
                (
                    envelope,
                    chain,
                    command,
                    sequence,
                    inner.journal.clone(),
                    inner.journal_fault.clone(),
                )
            };
            let (append_failure, readable_failure) = match journal {
                Some(journal) if prior_fault.is_none() => match journal.append(sequence, &envelope)
                {
                    Ok(append) => (None, append.readable_error),
                    Err(fault) => (Some(fault), None),
                },
                _ => (None, None),
            };
            let (emitter, observers, handler, missing) = {
                let mut inner = self.0.lock().expect("Actions queue poisoned");
                if let Some(mut fault) = append_failure.clone() {
                    fault.failed_genus = envelope
                        .0
                        .get("_genus")
                        .and_then(Value::as_str)
                        .map(str::to_owned);
                    inner.journal_fault = Some(fault);
                }
                let handler = inner
                    .handlers
                    .get(envelope.prefix().expect("internally encoded envelope"))
                    .map(|r| r.listener.clone());
                let missing = command && handler.is_none();
                let emitter = Emitter {
                    registry: self.clone(),
                    origin: envelope.clone(),
                    chain,
                    persistence_error: inner.journal_fault.clone(),
                };
                (
                    emitter,
                    inner.observers.values().cloned().collect::<Vec<_>>(),
                    handler,
                    missing,
                )
            };
            if let Some(fault) = append_failure.or(readable_failure) {
                emitter.error::<Error::Log::Storage::Raise>(fault);
            }
            if let Some(fault) = emitter.persistence_error.clone() {
                if let Some(mut settlement) = envelope
                    .payload::<Clicking::Session::Request::End>()
                    .expect("typed settlement")
                {
                    if settlement.result.error.is_none() {
                        emitter.error::<Error::Log::Storage::Raise>(fault.clone());
                        settlement.result.error = Some(fault);
                        emitter.emit::<Clicking::Session::Request::End>(settlement);
                        continue;
                    }
                }
                if let Some(mut view) = envelope
                    .payload::<Log::History::Snapshot::Update>()
                    .expect("typed log view")
                {
                    if view.storage_error.is_none() {
                        emitter.error::<Error::Log::Storage::Raise>(fault.clone());
                        view.storage_error = Some(fault);
                        emitter.emit::<Log::History::Snapshot::Update>(view);
                        continue;
                    }
                }
            }
            for callback in observers.into_iter().chain(handler) {
                if let Err(fault) = callback(&envelope, &emitter) {
                    emitter.error::<Error::Dispatch::Validation::Raise>(fault);
                }
            }
            if missing {
                emitter.error::<Error::Dispatch::Validation::Raise>(Fault::new(
                    "unregistered_action",
                    "Command has no registered handler.",
                    false,
                ));
            }
        }
    }
}

/// Opaque continuation supplied to handlers and native callbacks; no route or state is exposed.
#[derive(Clone)]
pub struct Emitter {
    registry: Registry,
    origin: KvEnvelope,
    chain: Chain,
    persistence_error: Option<Fault>,
}

impl Emitter {
    fn log_snapshot(&self) -> LogSnapshot {
        let (storage_error, journal) = {
            let inner = self.registry.0.lock().expect("Actions queue poisoned");
            (inner.journal_fault.clone(), inner.journal.clone())
        };
        let mut view = LogSnapshot {
            storage_error,
            readable: None,
        };
        if let Some(journal) = journal {
            match journal.readable_log() {
                Ok(file) => view.readable = file,
                Err(fault) => {
                    self.error::<Error::Log::Storage::Raise>(fault.clone());
                    view.storage_error = Some(fault);
                }
            }
        }
        view
    }

    /// Opaque correlation token matching the originating request.
    pub fn correlation(&self) -> CorrelationId {
        CorrelationId {
            subject: self.chain.subject.clone(),
            build_id: self.chain.build_id,
            action: self.chain.action,
            root: self.chain.root,
        }
    }

    /// Downgrade this continuation so long-lived timers/callbacks cannot retain the bus.
    pub fn downgrade(&self) -> WeakEmitter {
        WeakEmitter {
            registry: Arc::downgrade(&self.registry.0),
            origin: self.origin.clone(),
            chain: self.chain.clone(),
        }
    }

    /// Emit a continuation action on the same correlation chain.
    pub fn emit<A: Action>(&self, payload: A::Payload) {
        if let Some(chain) = self.chain.continued() {
            self.registry.enqueue::<A>(payload, chain);
        } else {
            self.registry.root_fault(Fault::new(
                "instance_exhausted",
                "Action continuation range is exhausted.",
                false,
            ));
        }
    }

    /// Dispatch a canonical error event attributed to this originating action.
    pub fn error<A: Action<Payload = Fault>>(&self, mut fault: Fault) {
        if fault.failed_genus.is_none() {
            fault.failed_genus = self
                .origin
                .0
                .get("_genus")
                .and_then(Value::as_str)
                .map(str::to_owned);
        }
        self.emit::<A>(fault);
    }
}

/// Non-owning continuation handle for timers and background workers.
#[derive(Clone)]
pub struct WeakEmitter {
    registry: Weak<Mutex<Inner>>,
    origin: KvEnvelope,
    chain: Chain,
}

impl WeakEmitter {
    /// Upgrade back to an emitter if the registry is still alive.
    pub fn upgrade(&self) -> Option<Emitter> {
        let registry = self.registry.upgrade()?;
        let persistence_error = registry
            .lock()
            .expect("Actions queue poisoned")
            .journal_fault
            .clone();
        Some(Emitter {
            registry: Registry(registry),
            origin: self.origin.clone(),
            chain: self.chain.clone(),
            persistence_error,
        })
    }
}
// end registry.rs
