// runtime.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Single-owner Actions runtime for AI2AutoClick: state transitions, hotkey capture, and rate control.

use crate::{
    build_info,
    contract::{
        Accessibility, AccessibilityPresentation, ActionJournal, ClickEmitted, ClickRateOutcome,
        ClickRateUpdate, Clicking, ControlResult, DEFAULT_CLICKS_PER_SEC_TENTHS, Emitter, Empty,
        EntityId, Error, Fault, Hotkey, HotkeyCaptureOutcome, HotkeyCapturePresentation,
        HotkeyConfigured, HotkeySpec, HotkeyUpdate, IdGeneration, MAX_CLICKS_PER_SEC_TENTHS,
        ModifierFlags, ObservationSink, OwnerClosed, Registry, RegistryBuilder, ScreenPoint,
        Settlement, StartClickingRequest, StartSource, StartupError, State, Status,
        StopClickingRequest, StopSource, ToggleClickingRequest, Ui, UiSurfaces,
        clamp_stepper_rate_tenths, parse_build_id, parse_ui_click_rate_input,
    },
    scheduler::{ClickScheduler, Clock, LiveClickWorker, SystemClock},
};
use ai2autoclick_native::{
    accessibility::AccessibilityApi,
    clicker::{ClickDevice, ClickExclusion},
    hotkey::HotkeyRegistrar,
};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicU64, Ordering},
};

/// Ephemeral transient-animation callback for skipped popup clicks (`P:A:no_side_channels`, zero journal/action_id writes).
pub type SparkleObserver = Arc<dyn Fn(ScreenPoint) + Send + Sync>;

/// Dependency bundle injected into the single owner runtime.
pub struct RuntimeDeps {
    /// Non-prompting and explicit-prompting Accessibility API boundary.
    pub accessibility: Arc<dyn AccessibilityApi>,
    /// Accessibility-gated synthetic left-click device.
    pub click_device: Arc<dyn ClickDevice>,
    /// Shared surface bounds excluded from synthetic clicks, updated by `Ui::Surfaces::Bounds::Update`.
    pub click_exclusion: ClickExclusion,
    /// Global hotkey registrar (Carbon / CGEventTap in production, mock in unit tests).
    pub hotkey_registrar: Arc<dyn HotkeyRegistrar>,
    /// Monotonic clock source (system clock in production, virtual clock in unit tests).
    pub clock: Arc<dyn Clock>,
    /// Optional write-ahead journal for durable owner sessions.
    pub journal: Option<Arc<dyn ActionJournal>>,
    /// Optional non-journaled transient-animation sink delivering popup sparkle deltas over `NativeObserver`.
    pub sparkle_observer: Option<SparkleObserver>,
    /// When true, spawn the live `Condvar` click worker thread; false drives clicks synchronously in tests.
    pub spawn_click_worker: bool,
}

impl RuntimeDeps {
    /// Build production dependencies using real macOS Accessibility, CoreGraphics, and Carbon seams.
    #[cfg(target_os = "macos")]
    pub fn system(journal: Option<Arc<dyn ActionJournal>>) -> Self {
        let accessibility: Arc<dyn AccessibilityApi> =
            Arc::new(ai2autoclick_native::accessibility::SystemAccessibility);
        let click_exclusion = ClickExclusion::new();
        let click_device: Arc<dyn ClickDevice> = Arc::new(
            ai2autoclick_native::clicker::GatedClickDevice::with_exclusion(
                accessibility.clone(),
                Arc::new(ai2autoclick_native::clicker::SystemClickDevice),
                click_exclusion.clone(),
            ),
        );
        let hotkey_registrar: Arc<dyn HotkeyRegistrar> =
            Arc::new(ai2autoclick_native::hotkey::SystemHotkeyRegistrar::new());
        Self {
            accessibility,
            click_device,
            click_exclusion,
            hotkey_registrar,
            clock: Arc::new(SystemClock::new()),
            journal,
            sparkle_observer: None,
            spawn_click_worker: true,
        }
    }
}

struct OwnerState {
    session_id: EntityId,
    status: Status,
    accessibility_revision: u64,
    capture: HotkeyCapturePresentation,
    closing: bool,
    closed: bool,
    scheduler: ClickScheduler,
    click_count: Arc<AtomicU64>,
    last_reported_clicks: u64,
    worker: Option<LiveClickWorker>,
}

impl OwnerState {
    fn new(session_id: EntityId, click_count: Arc<AtomicU64>) -> Self {
        let status = Status::off();
        let capture = HotkeyCapturePresentation {
            capturing: false,
            held_modifiers: ModifierFlags::default(),
            active_hotkey: status.hotkey.clone(),
        };
        Self {
            session_id,
            status,
            accessibility_revision: 0,
            capture,
            closing: false,
            closed: false,
            scheduler: ClickScheduler::new(DEFAULT_CLICKS_PER_SEC_TENTHS),
            click_count,
            last_reported_clicks: 0,
            worker: None,
        }
    }

    fn sync_click_count(&mut self) -> u64 {
        let total = self.click_count.load(Ordering::Acquire);
        self.status.click_count = total;
        total
    }

    fn settle(events: &Emitter, status: &Status, error: Option<Fault>, snapshot: bool) {
        if snapshot {
            events.emit::<Clicking::Session::Snapshot::Update>(status.clone());
        }
        events.emit::<Clicking::Session::Request::End>(Settlement {
            correlation: events.correlation(),
            result: ControlResult {
                status: Some(status.clone()),
                error,
            },
        });
    }

    fn stop_clicking(&mut self, events: &Emitter, now_ms: u64, clear_error: bool) {
        self.scheduler.stop();
        if let Some(worker) = &self.worker {
            worker.stop();
        }
        let total = self.sync_click_count();
        if total > self.last_reported_clicks {
            self.last_reported_clicks = total;
            events.emit::<Clicking::Emitter::Click::Progress>(ClickEmitted {
                click_count: total,
                monotonic_ms: now_ms,
            });
        }
        let changed = self.status.is_on != Some(false)
            || self.status.desired_on
            || self.status.state != State::Off
            || self.status.operation_id.is_some();
        self.status.desired_on = false;
        self.status.is_on = Some(false);
        self.status.operation_id = None;
        if clear_error || self.status.state != State::Error {
            self.status.state = State::Off;
        }
        if changed {
            self.status.revision += 1;
            events.emit::<Clicking::Session::State::Update>(self.status.clone());
        }
    }

    fn reconcile_accessibility_trust(&mut self, trusted: bool) -> bool {
        let mut status_changed = self.status.accessibility_trusted != Some(trusted);
        self.status.accessibility_trusted = Some(trusted);
        // Clear sticky State::Error back to Off once Accessibility becomes trusted while idle.
        if trusted && !self.status.desired_on && self.status.state == State::Error {
            self.status.is_on = Some(false);
            self.status.state = State::Off;
            self.status.revision += 1;
            status_changed = true;
        }
        status_changed
    }
}

/// Constructed owner runtime with an attached `Registry` and optional deterministic stepping.
pub struct OwnerRuntime {
    registry: Registry,
    state: Arc<Mutex<OwnerState>>,
    clock: Arc<dyn Clock>,
    click_device: Arc<dyn ClickDevice>,
    hotkey_registrar: Arc<dyn HotkeyRegistrar>,
    sparkle_observer: Option<SparkleObserver>,
}

impl OwnerRuntime {
    /// Register all AI2AutoClick domain handlers and build the single owner `Registry`.
    pub fn start(deps: RuntimeDeps) -> Result<Self, StartupError> {
        Self::start_with_observer(deps, None)
    }

    /// Build the owner runtime, attaching `initial_observer` BEFORE emitting startup actions.
    pub fn start_with_observer(
        deps: RuntimeDeps,
        initial_observer: Option<Arc<dyn ObservationSink>>,
    ) -> Result<Self, StartupError> {
        let session_id = IdGeneration::next_id::<Clicking::Session::Query::Begin>(&Empty {})
            .map_err(|fault| StartupError(fault.message))?;
        let click_count = Arc::new(AtomicU64::new(0));
        let state = Arc::new(Mutex::new(OwnerState::new(session_id, click_count.clone())));
        let mut builder = RegistryBuilder::default();
        builder.build_id(parse_build_id(build_info::VERSION));
        if let Some(journal) = deps.journal {
            builder.journal(journal);
        }

        // Clicking::Session::Query::Begin
        {
            let state = state.clone();
            let accessibility = deps.accessibility.clone();
            builder.on::<Clicking::Session::Query::Begin>(move |_, events| {
                let mut guard = state.lock().expect("owner state poisoned");
                guard.sync_click_count();
                let trusted = accessibility.is_trusted();
                let prev = guard.status.accessibility_trusted;
                let recovered = guard.reconcile_accessibility_trust(trusted);
                if prev != Some(trusted) {
                    guard.accessibility_revision += 1;
                    events.emit::<Accessibility::Trust::State::Update>(AccessibilityPresentation {
                        revision: guard.accessibility_revision,
                        trusted: Some(trusted),
                    });
                }
                let snapshot = guard.status.clone();
                drop(guard);
                if recovered {
                    events.emit::<Clicking::Session::State::Update>(snapshot.clone());
                }
                OwnerState::settle(events, &snapshot, None, true);
                Ok(())
            })?;
        }

        // Clicking::Session::Start::Begin (ONLY Hotkey or MCP)
        {
            let state = state.clone();
            let accessibility = deps.accessibility.clone();
            let clock = deps.clock.clone();
            builder.on::<Clicking::Session::Start::Begin>(
                move |request: StartClickingRequest, events| {
                    let mut guard = state.lock().expect("owner state poisoned");
                    guard.sync_click_count();
                    if guard.closing {
                        let snapshot = guard.status.clone();
                        drop(guard);
                        let fault =
                            Fault::new("owner_closing", "The owner is shutting down.", false);
                        events.error::<Error::Dispatch::Validation::Raise>(fault.clone());
                        OwnerState::settle(events, &snapshot, Some(fault), false);
                        return Ok(());
                    }
                    if let Some(tenths) = request.clicks_per_sec_tenths {
                        if tenths > MAX_CLICKS_PER_SEC_TENTHS {
                            let snapshot = guard.status.clone();
                            drop(guard);
                            let fault = Fault::new(
                                "invalid_click_rate",
                                "clicks_per_sec must be between 0.0 and 200.0.",
                                true,
                            );
                            events.error::<Error::Dispatch::Validation::Raise>(fault.clone());
                            OwnerState::settle(events, &snapshot, Some(fault), false);
                            return Ok(());
                        }
                        guard.status.clicks_per_sec_tenths = tenths;
                        guard.status.clicks_per_sec = f64::from(tenths) / 10.0;
                        let now = clock.now_nanos();
                        guard.scheduler.set_rate(tenths, now);
                        if let Some(worker) = &guard.worker {
                            worker.set_rate(tenths);
                        }
                        events.emit::<Clicking::Rate::Set::End>(ClickRateOutcome {
                            clicks_per_sec_tenths: tenths,
                        });
                    }
                    let trusted = accessibility.is_trusted();
                    guard.status.accessibility_trusted = Some(trusted);
                    guard.accessibility_revision += 1;
                    events.emit::<Accessibility::Trust::State::Update>(AccessibilityPresentation {
                        revision: guard.accessibility_revision,
                        trusted: Some(trusted),
                    });
                    if !trusted {
                        guard.scheduler.stop();
                        if let Some(worker) = &guard.worker {
                            worker.stop();
                        }
                        guard.status.desired_on = false;
                        guard.status.is_on = None;
                        guard.status.state = State::Error;
                        guard.status.operation_id = None;
                        guard.status.revision += 1;
                        let snapshot = guard.status.clone();
                        drop(guard);
                        let fault = Fault::new(
                            "accessibility_required",
                            "Enable Accessibility for AI2AutoClick in System Settings.",
                            true,
                        );
                        events.error::<Error::Native::Accessibility::Raise>(fault.clone());
                        events.emit::<Clicking::Session::State::Update>(snapshot.clone());
                        OwnerState::settle(events, &snapshot, Some(fault), true);
                        return Ok(());
                    }
                    let op_id = IdGeneration::next_id::<Clicking::Session::Start::Begin>(&request)
                        .map(|id| id.to_string())
                        .ok();
                    let now = clock.now_nanos();
                    guard.scheduler.start(now);
                    if let Some(worker) = &guard.worker {
                        worker.start();
                    }
                    guard.status.desired_on = true;
                    guard.status.is_on = Some(true);
                    guard.status.state = State::On;
                    guard.status.operation_id = op_id;
                    guard.status.revision += 1;
                    let snapshot = guard.status.clone();
                    drop(guard);
                    events.emit::<Clicking::Session::State::Update>(snapshot.clone());
                    OwnerState::settle(events, &snapshot, None, true);
                    Ok(())
                },
            )?;
        }

        // Clicking::Session::Stop::Begin (Hotkey, MenuBar, MCP, Quit — NEVER starts clicking)
        {
            let state = state.clone();
            let clock = deps.clock.clone();
            builder.on::<Clicking::Session::Stop::Begin>(
                move |_request: StopClickingRequest, events| {
                    let now_ms = clock.now_nanos() / 1_000_000;
                    let mut guard = state.lock().expect("owner state poisoned");
                    guard.stop_clicking(events, now_ms, true);
                    let snapshot = guard.status.clone();
                    drop(guard);
                    OwnerState::settle(events, &snapshot, None, true);
                    Ok(())
                },
            )?;
        }

        // Clicking::Session::Toggle::Begin (Hotkey or Popup — never MenuBar)
        {
            let state = state.clone();
            builder.on::<Clicking::Session::Toggle::Begin>(
                move |request: ToggleClickingRequest, events| {
                    let currently_on = {
                        let guard = state.lock().expect("owner state poisoned");
                        guard.status.is_on == Some(true) || guard.status.desired_on
                    };
                    if currently_on {
                        let source = match request.source {
                            StartSource::Hotkey => StopSource::Hotkey,
                            StartSource::Popup => StopSource::Popup,
                            StartSource::Mcp => StopSource::Mcp,
                        };
                        events
                            .emit::<Clicking::Session::Stop::Begin>(StopClickingRequest { source });
                    } else {
                        events.emit::<Clicking::Session::Start::Begin>(StartClickingRequest {
                            source: request.source,
                            clicks_per_sec_tenths: None,
                        });
                    }
                    Ok(())
                },
            )?;
        }

        // Clicking::Rate::Set::Begin (handles MCP Tenths, UI RawText, and UI StepperValue in Rust)
        {
            let state = state.clone();
            let clock = deps.clock.clone();
            builder.on::<Clicking::Rate::Set::Begin>(move |request: ClickRateUpdate, events| {
                let mut guard = state.lock().expect("owner state poisoned");
                guard.sync_click_count();
                let tenths = match request {
                    ClickRateUpdate::Tenths {
                        clicks_per_sec_tenths,
                        clamp,
                    } => {
                        if !clamp && clicks_per_sec_tenths > MAX_CLICKS_PER_SEC_TENTHS {
                            let snapshot = guard.status.clone();
                            drop(guard);
                            let fault = Fault::new(
                                "invalid_click_rate",
                                "clicks_per_sec must be between 0.0 and 200.0.",
                                true,
                            );
                            events.error::<Error::Dispatch::Validation::Raise>(fault.clone());
                            OwnerState::settle(events, &snapshot, Some(fault), false);
                            return Ok(());
                        }
                        clicks_per_sec_tenths.min(MAX_CLICKS_PER_SEC_TENTHS)
                    }
                    ClickRateUpdate::RawText { raw } => {
                        parse_ui_click_rate_input(&raw, guard.status.clicks_per_sec_tenths)
                    }
                    ClickRateUpdate::StepperValue { value } => clamp_stepper_rate_tenths(value),
                };
                let now = clock.now_nanos();
                guard.scheduler.set_rate(tenths, now);
                if let Some(worker) = &guard.worker {
                    worker.set_rate(tenths);
                }
                guard.status.clicks_per_sec_tenths = tenths;
                guard.status.clicks_per_sec = f64::from(tenths) / 10.0;
                guard.status.revision += 1;
                let snapshot = guard.status.clone();
                drop(guard);
                events.emit::<Clicking::Rate::Set::End>(ClickRateOutcome {
                    clicks_per_sec_tenths: tenths,
                });
                events.emit::<Clicking::Session::State::Update>(snapshot.clone());
                OwnerState::settle(events, &snapshot, None, true);
                Ok(())
            })?;
        }

        // Clicking::Session::Quit::Begin — drops OwnerState mutex BEFORE joining worker / unregistering hotkey (QUAL-2)
        {
            let state = state.clone();
            let clock = deps.clock.clone();
            let hotkey_registrar = deps.hotkey_registrar.clone();
            builder.on::<Clicking::Session::Quit::Begin>(move |_, events| {
                let now_ms = clock.now_nanos() / 1_000_000;
                let (mut worker, closed, snapshot) = {
                    let mut guard = state.lock().expect("owner state poisoned");
                    guard.closing = true;
                    guard.stop_clicking(events, now_ms, true);
                    let worker = guard.worker.take();
                    guard.closed = true;
                    let closed = OwnerClosed {
                        session_id: guard.session_id.clone(),
                        revision: guard.status.revision,
                    };
                    let snapshot = guard.status.clone();
                    (worker, closed, snapshot)
                };
                // OwnerState lock is dropped BEFORE blocking thread joins!
                if let Some(ref mut w) = worker {
                    w.shutdown();
                }
                hotkey_registrar.unregister();
                events.emit::<Clicking::Session::Quit::End>(closed);
                OwnerState::settle(events, &snapshot, None, true);
                Ok(())
            })?;
        }

        // Accessibility::Trust::Query::Begin (non-prompting, on menu open)
        {
            let state = state.clone();
            let clock = deps.clock.clone();
            let accessibility = deps.accessibility.clone();
            builder.on::<Accessibility::Trust::Query::Begin>(move |_, events| {
                let trusted = accessibility.is_trusted();
                let now_ms = clock.now_nanos() / 1_000_000;
                let mut guard = state.lock().expect("owner state poisoned");
                guard.sync_click_count();
                guard.accessibility_revision += 1;
                let presentation = AccessibilityPresentation {
                    revision: guard.accessibility_revision,
                    trusted: Some(trusted),
                };
                guard.reconcile_accessibility_trust(trusted);
                if !trusted && guard.status.is_on == Some(true) {
                    guard.stop_clicking(events, now_ms, false);
                }
                let status = guard.status.clone();
                drop(guard);
                events.emit::<Accessibility::Trust::State::Update>(presentation);
                events.emit::<Clicking::Session::State::Update>(status);
                Ok(())
            })?;
        }

        // Accessibility::Trust::Inspect::Begin (non-prompting, on hover)
        {
            let state = state.clone();
            let accessibility = deps.accessibility.clone();
            builder.on::<Accessibility::Trust::Inspect::Begin>(move |_, events| {
                let trusted = accessibility.is_trusted();
                let mut guard = state.lock().expect("owner state poisoned");
                guard.sync_click_count();
                guard.accessibility_revision += 1;
                let presentation = AccessibilityPresentation {
                    revision: guard.accessibility_revision,
                    trusted: Some(trusted),
                };
                guard.reconcile_accessibility_trust(trusted);
                let status = guard.status.clone();
                drop(guard);
                events.emit::<Accessibility::Trust::State::Update>(presentation);
                events.emit::<Clicking::Session::State::Update>(status);
                Ok(())
            })?;
        }

        // Accessibility::Trust::Install::Begin (explicit prompting ONLY on user Install click)
        {
            let state = state.clone();
            let accessibility = deps.accessibility.clone();
            builder.on::<Accessibility::Trust::Install::Begin>(move |_, events| {
                let (trusted, fault) = match accessibility.request_prompt() {
                    Ok(trusted) => (trusted, None),
                    Err(fault) => (accessibility.is_trusted(), Some(fault)),
                };
                let mut guard = state.lock().expect("owner state poisoned");
                guard.sync_click_count();
                guard.accessibility_revision += 1;
                let presentation = AccessibilityPresentation {
                    revision: guard.accessibility_revision,
                    trusted: Some(trusted),
                };
                guard.reconcile_accessibility_trust(trusted);
                let status = guard.status.clone();
                drop(guard);
                if let Some(fault) = fault {
                    events.error::<Error::Native::Accessibility::Raise>(fault);
                }
                events.emit::<Accessibility::Trust::Install::End>(Empty {});
                events.emit::<Accessibility::Trust::State::Update>(presentation);
                events.emit::<Clicking::Session::State::Update>(status);
                Ok(())
            })?;
        }

        // Hotkey::Capture::Shortcut::Begin (unified Operation word `Shortcut`)
        {
            let state = state.clone();
            builder.on::<Hotkey::Capture::Shortcut::Begin>(move |_, events| {
                let mut guard = state.lock().expect("owner state poisoned");
                guard.capture.capturing = true;
                guard.capture.held_modifiers = ModifierFlags::default();
                let presentation = guard.capture.clone();
                drop(guard);
                events.emit::<Hotkey::Capture::State::Update>(presentation);
                Ok(())
            })?;
        }

        // Hotkey::Capture::Shortcut::Progress
        {
            let state = state.clone();
            builder.on::<Hotkey::Capture::Shortcut::Progress>(move |flags, events| {
                let mut guard = state.lock().expect("owner state poisoned");
                if !guard.capture.capturing {
                    return Ok(());
                }
                guard.capture.held_modifiers = flags;
                let presentation = guard.capture.clone();
                drop(guard);
                events.emit::<Hotkey::Capture::State::Update>(presentation);
                Ok(())
            })?;
        }

        // Hotkey::Capture::Shortcut::End (Committed or Cleared — delegates state ownership to Configure!)
        {
            let state = state.clone();
            builder.on::<Hotkey::Capture::Shortcut::End>(
                move |outcome: HotkeyCaptureOutcome, events| {
                    let target = match outcome {
                        HotkeyCaptureOutcome::Committed { hotkey } => {
                            hotkey.validate()?;
                            Some(hotkey)
                        }
                        HotkeyCaptureOutcome::Cleared => None,
                    };
                    {
                        let mut guard = state.lock().expect("owner state poisoned");
                        guard.capture.capturing = false;
                        guard.capture.held_modifiers = ModifierFlags::default();
                    }
                    events.emit::<Hotkey::Shortcut::Configure::Begin>(HotkeyUpdate {
                        hotkey: target,
                    });
                    Ok(())
                },
            )?;
        }

        // Hotkey::Shortcut::Configure::Begin (single source of truth for BOTH status.hotkey and capture.active_hotkey)
        {
            let state = state.clone();
            let registrar = deps.hotkey_registrar.clone();
            builder.on::<Hotkey::Shortcut::Configure::Begin>(
                move |update: HotkeyUpdate, events| {
                    if let Some(ref spec) = update.hotkey {
                        spec.validate()?;
                    }
                    let weak = events.downgrade();
                    let callback = Arc::new(move || {
                        if let Some(emitter) = weak.upgrade() {
                            emitter.emit::<Hotkey::Shortcut::Trigger::Update>(Empty {});
                            emitter.emit::<Clicking::Session::Toggle::Begin>(
                                ToggleClickingRequest {
                                    source: StartSource::Hotkey,
                                },
                            );
                        }
                    });
                    let outcome = registrar.register(update.hotkey, callback);
                    // Always query actual OS registrar truth so status.hotkey and capture.active_hotkey never desync.
                    let actual = registrar.active_hotkey();
                    let (capture, status) = {
                        let mut guard = state.lock().expect("owner state poisoned");
                        guard.status.hotkey = actual.clone();
                        guard.capture.active_hotkey = actual.clone();
                        guard.capture.capturing = false;
                        guard.capture.held_modifiers = ModifierFlags::default();
                        guard.status.revision += 1;
                        (guard.capture.clone(), guard.status.clone())
                    };
                    match outcome {
                        Ok(()) => {
                            events.emit::<Hotkey::Shortcut::Configure::End>(HotkeyConfigured {
                                hotkey: actual,
                                registered: true,
                            });
                            events.emit::<Hotkey::Capture::State::Update>(capture);
                            events.emit::<Clicking::Session::State::Update>(status);
                        }
                        Err(fault) => {
                            events.error::<Error::Native::Hotkey::Raise>(fault);
                            events.emit::<Hotkey::Shortcut::Configure::End>(HotkeyConfigured {
                                hotkey: actual,
                                registered: false,
                            });
                            events.emit::<Hotkey::Capture::State::Update>(capture);
                            events.emit::<Clicking::Session::State::Update>(status);
                        }
                    }
                    Ok(())
                },
            )?;
        }

        // Ui::Surfaces::Bounds::Update (update shared self-surface click exclusion rects)
        {
            let exclusion = deps.click_exclusion.clone();
            builder.on::<Ui::Surfaces::Bounds::Update>(move |surfaces: UiSurfaces, _events| {
                exclusion.update(surfaces);
                Ok(())
            })?;
        }

        builder.require::<Clicking::Session::Query::Begin>();
        builder.require::<Clicking::Session::Start::Begin>();
        builder.require::<Clicking::Session::Stop::Begin>();
        builder.require::<Clicking::Session::Toggle::Begin>();
        builder.require::<Clicking::Rate::Set::Begin>();
        builder.require::<Clicking::Session::Quit::Begin>();
        builder.require::<Accessibility::Trust::Query::Begin>();
        builder.require::<Accessibility::Trust::Inspect::Begin>();
        builder.require::<Accessibility::Trust::Install::Begin>();
        builder.require::<Hotkey::Shortcut::Configure::Begin>();
        builder.require::<Hotkey::Capture::Shortcut::Begin>();
        builder.require::<Hotkey::Capture::Shortcut::Progress>();
        builder.require::<Hotkey::Capture::Shortcut::End>();
        builder.require::<Ui::Surfaces::Bounds::Update>();

        let registry = builder.build()?;
        if let Some(observer) = initial_observer {
            registry.observe(observer);
        }

        // Register default hotkey on startup AFTER observer attachment (without prompting for Accessibility!).
        registry.emit::<Hotkey::Shortcut::Configure::Begin>(HotkeyUpdate {
            hotkey: Some(HotkeySpec::default_hotkey()),
        });

        // Optionally start live background click worker thread for production runs.
        if deps.spawn_click_worker {
            let sparkle_state = state.clone();
            let sparkle_sink = deps.sparkle_observer.clone();
            let worker_state = state.clone();
            let worker_registry = registry.clone();
            let worker = LiveClickWorker::spawn(
                DEFAULT_CLICKS_PER_SEC_TENTHS,
                deps.clock.clone(),
                deps.click_device.clone(),
                click_count,
                Arc::new(move |point| {
                    let active = {
                        let guard = sparkle_state.lock().expect("owner state poisoned");
                        guard.status.desired_on && !guard.closing
                    };
                    if active && let Some(ref observer) = sparkle_sink {
                        observer(point);
                    }
                }),
                Arc::new(move |fault| {
                    let status = {
                        let mut guard = worker_state.lock().expect("owner state poisoned");
                        // Ignore stale fault reports if user already stopped clicking or owner is closing (QUAL-10).
                        if !guard.status.desired_on || guard.closing {
                            return;
                        }
                        guard.sync_click_count();
                        guard.status.desired_on = false;
                        guard.status.is_on = None;
                        guard.status.state = State::Error;
                        guard.status.operation_id = None;
                        guard.status.revision += 1;
                        guard.status.clone()
                    };
                    worker_registry.emit::<Error::Native::Click::Raise>(fault);
                    worker_registry.emit::<Clicking::Session::State::Update>(status);
                }),
            )
            .map_err(|error| StartupError(error.to_string()))?;
            state.lock().expect("owner state poisoned").worker = Some(worker);
        }

        Ok(Self {
            registry,
            state,
            clock: deps.clock,
            click_device: deps.click_device,
            hotkey_registrar: deps.hotkey_registrar,
            sparkle_observer: deps.sparkle_observer,
        })
    }

    /// Borrow the owner's single Actions `Registry`.
    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// Immediately halt the live click worker without waiting behind any queued Actions (ARCH-1).
    pub fn emergency_stop(&self) {
        let mut guard = self.state.lock().expect("owner state poisoned");
        guard.scheduler.stop();
        if let Some(worker) = &guard.worker {
            worker.stop();
        }
    }

    /// Deterministically drive any clicks due at the current `Clock` instant (for zero-sleep unit tests).
    ///
    /// Click counts update atomically without emitting per-click root Actions (zero `action_id` exhaustion);
    /// skipped popup clicks notify `sparkle_observer` transiently with zero journal writes.
    pub fn step_scheduler(&self) -> Result<u64, Fault> {
        let now = self.clock.now_nanos();
        let outcome = {
            let mut guard = self.state.lock().expect("owner state poisoned");
            guard.scheduler.poll_due(now, self.click_device.as_ref())
        };
        match outcome {
            Ok(report) => {
                if report.emitted > 0 {
                    let mut guard = self.state.lock().expect("owner state poisoned");
                    guard
                        .click_count
                        .fetch_add(report.emitted, Ordering::AcqRel);
                    guard.sync_click_count();
                }
                if let Some(ref observer) = self.sparkle_observer {
                    for point in report.sparkles {
                        observer(point);
                    }
                }
                Ok(report.emitted)
            }
            Err(fault) => {
                let status = {
                    let mut guard = self.state.lock().expect("owner state poisoned");
                    guard.sync_click_count();
                    guard.status.desired_on = false;
                    guard.status.is_on = None;
                    guard.status.state = State::Error;
                    guard.status.operation_id = None;
                    guard.status.revision += 1;
                    guard.status.clone()
                };
                self.registry
                    .emit::<Error::Native::Click::Raise>(fault.clone());
                self.registry
                    .emit::<Clicking::Session::State::Update>(status);
                Err(fault)
            }
        }
    }

    /// Read a snapshot of the current observed status (always reflecting the live atomic click count).
    pub fn status(&self) -> Status {
        let mut guard = self.state.lock().expect("owner state poisoned");
        guard.sync_click_count();
        guard.status.clone()
    }
}

impl Drop for OwnerRuntime {
    fn drop(&mut self) {
        let mut worker = {
            let Ok(mut guard) = self.state.lock() else {
                self.hotkey_registrar.unregister();
                return;
            };
            guard.closing = true;
            guard.scheduler.stop();
            guard.worker.take()
        };
        // Lock is dropped BEFORE joining worker thread or unregistering hotkey (QUAL-2).
        if let Some(ref mut w) = worker {
            w.shutdown();
        }
        self.hotkey_registrar.unregister();
    }
}
// end runtime.rs
