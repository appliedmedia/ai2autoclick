// runtime.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Single-owner Actions runtime for AI2AutoClick: state transitions, hotkey capture, and rate control.

use crate::{
    contract::{
        Accessibility, AccessibilityPresentation, ActionJournal, ClickEmitted, ClickRateOutcome,
        ClickRateUpdate, Clicking, ControlResult, DEFAULT_CLICKS_PER_SEC_TENTHS, Emitter, Empty,
        EntityId, Error, Fault, Hotkey, HotkeyCapturePresentation, HotkeyConfigured, HotkeySpec,
        HotkeyUpdate, IdGeneration, MAX_CLICKS_PER_SEC_TENTHS, ModifierFlags, OwnerClosed,
        Registry, RegistryBuilder, Settlement, StartClickingRequest, StartSource, StartupError,
        State, Status, StopClickingRequest, StopSource, ToggleClickingRequest,
    },
    scheduler::{ClickScheduler, Clock, LiveClickWorker, SystemClock},
};
use ai2autoclick_native::{
    accessibility::AccessibilityApi, clicker::ClickDevice, hotkey::HotkeyRegistrar,
};
use std::sync::{Arc, Mutex};

/// Dependency bundle injected into the single owner runtime.
pub struct RuntimeDeps {
    /// Non-prompting and explicit-prompting Accessibility API boundary.
    pub accessibility: Arc<dyn AccessibilityApi>,
    /// Accessibility-gated synthetic left-click device.
    pub click_device: Arc<dyn ClickDevice>,
    /// Global hotkey registrar (Carbon / CGEventTap in production, mock in unit tests).
    pub hotkey_registrar: Arc<dyn HotkeyRegistrar>,
    /// Monotonic clock source (system clock in production, virtual clock in unit tests).
    pub clock: Arc<dyn Clock>,
    /// Optional write-ahead journal for durable owner sessions.
    pub journal: Option<Arc<dyn ActionJournal>>,
    /// When true, spawn the live `Condvar` click worker thread; false drives clicks synchronously in tests.
    pub spawn_click_worker: bool,
}

impl RuntimeDeps {
    /// Build production dependencies using real macOS Accessibility, CoreGraphics, and Carbon seams.
    #[cfg(target_os = "macos")]
    pub fn system(journal: Option<Arc<dyn ActionJournal>>) -> Self {
        let accessibility: Arc<dyn AccessibilityApi> =
            Arc::new(ai2autoclick_native::accessibility::SystemAccessibility);
        let click_device: Arc<dyn ClickDevice> =
            Arc::new(ai2autoclick_native::clicker::GatedClickDevice::new(
                accessibility.clone(),
                Arc::new(ai2autoclick_native::clicker::SystemClickDevice),
            ));
        let hotkey_registrar: Arc<dyn HotkeyRegistrar> =
            Arc::new(ai2autoclick_native::hotkey::SystemHotkeyRegistrar::new());
        Self {
            accessibility,
            click_device,
            hotkey_registrar,
            clock: Arc::new(SystemClock::new()),
            journal,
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
    worker: Option<LiveClickWorker>,
}

impl OwnerState {
    fn new(session_id: EntityId) -> Self {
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
            worker: None,
        }
    }

    fn settle(events: &Emitter, status: &Status, error: Option<Fault>, snapshot: bool) {
        if let Some(error) = &error {
            events.error::<Error::Dispatch::Validation::Raise>(error.clone());
        }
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

    fn stop_clicking(&mut self, events: &Emitter, clear_error: bool) {
        self.scheduler.stop();
        if let Some(worker) = &self.worker {
            worker.stop();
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
}

/// Constructed owner runtime with an attached `Registry` and optional deterministic stepping.
pub struct OwnerRuntime {
    registry: Registry,
    state: Arc<Mutex<OwnerState>>,
    clock: Arc<dyn Clock>,
    click_device: Arc<dyn ClickDevice>,
    hotkey_registrar: Arc<dyn HotkeyRegistrar>,
}

impl OwnerRuntime {
    /// Register all AI2AutoClick domain handlers and build the single owner `Registry`.
    pub fn start(deps: RuntimeDeps) -> Result<Self, StartupError> {
        let session_id = IdGeneration::next_id::<Clicking::Session::Query::Begin>(&Empty {})
            .map_err(|fault| StartupError(fault.message))?;
        let state = Arc::new(Mutex::new(OwnerState::new(session_id)));
        let mut builder = RegistryBuilder::default();
        if let Some(journal) = deps.journal {
            builder.journal(journal);
        }

        // Clicking::Session::Query::Begin
        {
            let state = state.clone();
            let accessibility = deps.accessibility.clone();
            builder.on::<Clicking::Session::Query::Begin>(move |_, events| {
                let mut guard = state.lock().expect("owner state poisoned");
                let trusted = accessibility.is_trusted();
                if guard.status.accessibility_trusted != Some(trusted) {
                    guard.status.accessibility_trusted = Some(trusted);
                    guard.accessibility_revision += 1;
                    events.emit::<Accessibility::Trust::State::Update>(AccessibilityPresentation {
                        revision: guard.accessibility_revision,
                        trusted: Some(trusted),
                    });
                }
                let snapshot = guard.status.clone();
                drop(guard);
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
                    if guard.closing {
                        let snapshot = guard.status.clone();
                        drop(guard);
                        OwnerState::settle(
                            events,
                            &snapshot,
                            Some(Fault::new(
                                "owner_closing",
                                "The owner is shutting down.",
                                false,
                            )),
                            false,
                        );
                        return Ok(());
                    }
                    if let Some(tenths) = request.clicks_per_sec_tenths {
                        if tenths > MAX_CLICKS_PER_SEC_TENTHS {
                            let snapshot = guard.status.clone();
                            drop(guard);
                            OwnerState::settle(
                                events,
                                &snapshot,
                                Some(Fault::new(
                                    "invalid_click_rate",
                                    "clicks_per_sec must be between 0.0 and 200.0.",
                                    true,
                                )),
                                false,
                            );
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
            builder.on::<Clicking::Session::Stop::Begin>(
                move |_request: StopClickingRequest, events| {
                    let mut guard = state.lock().expect("owner state poisoned");
                    guard.stop_clicking(events, true);
                    let snapshot = guard.status.clone();
                    drop(guard);
                    OwnerState::settle(events, &snapshot, None, true);
                    Ok(())
                },
            )?;
        }

        // Clicking::Session::Toggle::Begin (Hotkey ONLY)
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

        // Clicking::Rate::Set::Begin
        {
            let state = state.clone();
            let clock = deps.clock.clone();
            builder.on::<Clicking::Rate::Set::Begin>(move |request: ClickRateUpdate, events| {
                let mut guard = state.lock().expect("owner state poisoned");
                if !request.clamp && request.clicks_per_sec_tenths > MAX_CLICKS_PER_SEC_TENTHS {
                    let snapshot = guard.status.clone();
                    drop(guard);
                    OwnerState::settle(
                        events,
                        &snapshot,
                        Some(Fault::new(
                            "invalid_click_rate",
                            "clicks_per_sec must be between 0.0 and 200.0.",
                            true,
                        )),
                        false,
                    );
                    return Ok(());
                }
                let tenths = request.clicks_per_sec_tenths.min(MAX_CLICKS_PER_SEC_TENTHS);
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

        // Clicking::Session::Quit::Begin
        {
            let state = state.clone();
            let hotkey_registrar = deps.hotkey_registrar.clone();
            builder.on::<Clicking::Session::Quit::Begin>(move |_, events| {
                let mut guard = state.lock().expect("owner state poisoned");
                guard.closing = true;
                guard.stop_clicking(events, true);
                if let Some(mut worker) = guard.worker.take() {
                    worker.shutdown();
                }
                hotkey_registrar.unregister();
                guard.closed = true;
                let closed = OwnerClosed {
                    session_id: guard.session_id.clone(),
                    revision: guard.status.revision,
                };
                let snapshot = guard.status.clone();
                drop(guard);
                events.emit::<Clicking::Session::Quit::End>(closed);
                OwnerState::settle(events, &snapshot, None, true);
                Ok(())
            })?;
        }

        // Accessibility::Trust::Query::Begin (non-prompting, on menu open)
        {
            let state = state.clone();
            let accessibility = deps.accessibility.clone();
            builder.on::<Accessibility::Trust::Query::Begin>(move |_, events| {
                let trusted = accessibility.is_trusted();
                let mut guard = state.lock().expect("owner state poisoned");
                guard.status.accessibility_trusted = Some(trusted);
                guard.accessibility_revision += 1;
                let presentation = AccessibilityPresentation {
                    revision: guard.accessibility_revision,
                    trusted: Some(trusted),
                };
                if !trusted && guard.status.is_on == Some(true) {
                    guard.stop_clicking(events, false);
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
                guard.status.accessibility_trusted = Some(trusted);
                guard.accessibility_revision += 1;
                let presentation = AccessibilityPresentation {
                    revision: guard.accessibility_revision,
                    trusted: Some(trusted),
                };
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
                let trusted = accessibility.request_prompt();
                let mut guard = state.lock().expect("owner state poisoned");
                guard.status.accessibility_trusted = Some(trusted);
                guard.accessibility_revision += 1;
                let presentation = AccessibilityPresentation {
                    revision: guard.accessibility_revision,
                    trusted: Some(trusted),
                };
                let status = guard.status.clone();
                drop(guard);
                events.emit::<Accessibility::Trust::Install::End>(Empty {});
                events.emit::<Accessibility::Trust::State::Update>(presentation);
                events.emit::<Clicking::Session::State::Update>(status);
                Ok(())
            })?;
        }

        // Hotkey::Capture::Mode::Begin
        {
            let state = state.clone();
            builder.on::<Hotkey::Capture::Mode::Begin>(move |_, events| {
                let mut guard = state.lock().expect("owner state poisoned");
                guard.capture.capturing = true;
                guard.capture.held_modifiers = ModifierFlags::default();
                let presentation = guard.capture.clone();
                drop(guard);
                events.emit::<Hotkey::Capture::State::Update>(presentation);
                Ok(())
            })?;
        }

        // Hotkey::Capture::Modifiers::Update
        {
            let state = state.clone();
            builder.on::<Hotkey::Capture::Modifiers::Update>(move |flags, events| {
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

        // Hotkey::Capture::Commit::End
        {
            let state = state.clone();
            builder.on::<Hotkey::Capture::Commit::End>(move |spec: HotkeySpec, events| {
                spec.validate()?;
                {
                    let mut guard = state.lock().expect("owner state poisoned");
                    guard.capture.capturing = false;
                    guard.capture.held_modifiers = ModifierFlags::default();
                    guard.capture.active_hotkey = Some(spec.clone());
                }
                events.emit::<Hotkey::Shortcut::Configure::Begin>(HotkeyUpdate {
                    hotkey: Some(spec),
                });
                Ok(())
            })?;
        }

        // Hotkey::Capture::Clear::End (click-away / focus loss / Escape -> None)
        {
            let state = state.clone();
            builder.on::<Hotkey::Capture::Clear::End>(move |_, events| {
                {
                    let mut guard = state.lock().expect("owner state poisoned");
                    guard.capture.capturing = false;
                    guard.capture.held_modifiers = ModifierFlags::default();
                    guard.capture.active_hotkey = None;
                }
                events.emit::<Hotkey::Shortcut::Configure::Begin>(HotkeyUpdate { hotkey: None });
                Ok(())
            })?;
        }

        // Hotkey::Shortcut::Configure::Begin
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
                    match registrar.register(update.hotkey.clone(), callback) {
                        Ok(()) => {
                            let mut guard = state.lock().expect("owner state poisoned");
                            guard.status.hotkey = update.hotkey.clone();
                            guard.capture.active_hotkey = update.hotkey.clone();
                            guard.capture.capturing = false;
                            guard.capture.held_modifiers = ModifierFlags::default();
                            guard.status.revision += 1;
                            let capture = guard.capture.clone();
                            let status = guard.status.clone();
                            drop(guard);
                            events.emit::<Hotkey::Shortcut::Configure::End>(HotkeyConfigured {
                                hotkey: update.hotkey,
                                registered: true,
                            });
                            events.emit::<Hotkey::Capture::State::Update>(capture);
                            events.emit::<Clicking::Session::State::Update>(status);
                        }
                        Err(fault) => {
                            let mut guard = state.lock().expect("owner state poisoned");
                            guard.capture.capturing = false;
                            guard.capture.held_modifiers = ModifierFlags::default();
                            let capture = guard.capture.clone();
                            let active = guard.status.hotkey.clone();
                            drop(guard);
                            events.error::<Error::Native::Hotkey::Raise>(fault);
                            events.emit::<Hotkey::Shortcut::Configure::End>(HotkeyConfigured {
                                hotkey: active,
                                registered: false,
                            });
                            events.emit::<Hotkey::Capture::State::Update>(capture);
                        }
                    }
                    Ok(())
                },
            )?;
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
        builder.require::<Hotkey::Capture::Mode::Begin>();
        builder.require::<Hotkey::Capture::Modifiers::Update>();
        builder.require::<Hotkey::Capture::Commit::End>();
        builder.require::<Hotkey::Capture::Clear::End>();

        let registry = builder.build()?;

        // Register default hotkey on startup (without prompting for Accessibility!).
        let initial_hotkey = Some(HotkeySpec::default_hotkey());
        registry.emit::<Hotkey::Shortcut::Configure::Begin>(HotkeyUpdate {
            hotkey: initial_hotkey,
        });

        // Optionally start live background click worker thread for production runs.
        if deps.spawn_click_worker {
            let worker_state = state.clone();
            let worker_registry = registry.clone();
            let worker = LiveClickWorker::spawn(
                DEFAULT_CLICKS_PER_SEC_TENTHS,
                deps.clock.clone(),
                deps.click_device.clone(),
                Arc::new(move |outcome| match outcome {
                    Ok((total, monotonic_ms)) => {
                        let status = {
                            let mut guard = worker_state.lock().expect("owner state poisoned");
                            guard.status.click_count = total;
                            guard.status.clone()
                        };
                        worker_registry.emit::<Clicking::Emitter::Click::Progress>(ClickEmitted {
                            click_count: total,
                            monotonic_ms,
                        });
                        worker_registry.emit::<Clicking::Session::State::Update>(status);
                    }
                    Err(fault) => {
                        let status = {
                            let mut guard = worker_state.lock().expect("owner state poisoned");
                            guard.status.desired_on = false;
                            guard.status.is_on = None;
                            guard.status.state = State::Error;
                            guard.status.operation_id = None;
                            guard.status.revision += 1;
                            guard.status.clone()
                        };
                        worker_registry.emit::<Error::Native::Click::Raise>(fault);
                        worker_registry.emit::<Clicking::Session::State::Update>(status);
                    }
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
        })
    }

    /// Borrow the owner's single Actions `Registry`.
    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// Deterministically drive any clicks due at the current `Clock` instant (for zero-sleep unit tests).
    pub fn step_scheduler(&self) -> Result<u64, Fault> {
        let now = self.clock.now_nanos();
        let outcome = {
            let mut guard = self.state.lock().expect("owner state poisoned");
            guard.scheduler.poll_due(now, self.click_device.as_ref())
        };
        match outcome {
            Ok(0) => Ok(0),
            Ok(emitted) => {
                let (total, status) = {
                    let mut guard = self.state.lock().expect("owner state poisoned");
                    guard.status.click_count = guard.scheduler.total_clicks();
                    (guard.status.click_count, guard.status.clone())
                };
                self.registry
                    .emit::<Clicking::Emitter::Click::Progress>(ClickEmitted {
                        click_count: total,
                        monotonic_ms: now / 1_000_000,
                    });
                self.registry
                    .emit::<Clicking::Session::State::Update>(status);
                Ok(emitted)
            }
            Err(fault) => {
                let status = {
                    let mut guard = self.state.lock().expect("owner state poisoned");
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

    /// Read a snapshot of the current observed status (test/owner diagnostic helper).
    pub fn status(&self) -> Status {
        self.state
            .lock()
            .expect("owner state poisoned")
            .status
            .clone()
    }
}

impl Drop for OwnerRuntime {
    fn drop(&mut self) {
        self.hotkey_registrar.unregister();
        if let Ok(mut guard) = self.state.lock() {
            if let Some(mut worker) = guard.worker.take() {
                worker.shutdown();
            }
        }
    }
}
// end runtime.rs
