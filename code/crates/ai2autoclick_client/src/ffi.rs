// ffi.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! UniFFI native intent/observation port and bus-driven delta UI projection host.

use crate::{
    contract::{
        Accessibility, ClickRateUpdate, Clicking, Empty, Error, Hotkey, HotkeyCaptureOutcome,
        HotkeySpec, KvEnvelope, Log, ModifierFlags, ObservationSink, Projection, ScreenRect,
        StartSource, StopClickingRequest, StopSource, ToggleClickingRequest, Ui, UiSurfaces,
        WebsiteCompletion,
    },
    ipc::{OwnerServer, for_current_user},
    projection::UiProjectionState,
    runtime::RuntimeDeps,
};
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

mod log;

/// Immutable compiled publication version, not a mutable owner-state getter.
#[uniffi::export]
pub fn build_version() -> String {
    crate::build_info::VERSION.into()
}

/// Canonical source/configuration/version identity for non-launching build verification.
#[uniffi::export]
pub fn build_stamp() -> String {
    crate::build_info::STAMP.into()
}

/// CoreGraphics `kCGEventSourceUserData` tag (`"AI2ACKLK"`) stamped on every synthetic click.
#[uniffi::export]
pub fn synthetic_click_user_data() -> i64 {
    crate::contract::SYNTHETIC_CLICK_USER_DATA
}

/// CoreGraphics global screen rectangle exported across UniFFI for self-surface exclusion.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct NativeScreenRect {
    /// Left edge in CoreGraphics display points.
    pub x: f64,
    /// Top edge in CoreGraphics display points.
    pub y: f64,
    /// Width in display points.
    pub width: f64,
    /// Height in display points.
    pub height: f64,
}

/// Validate and convert an optional UniFFI screen rect into a finite, positive-area `ScreenRect`.
fn sanitize_screen_rect(rect: Option<NativeScreenRect>) -> Option<ScreenRect> {
    let rect = rect?;
    if !rect.x.is_finite()
        || !rect.y.is_finite()
        || !rect.width.is_finite()
        || !rect.height.is_finite()
        || rect.width <= 0.0
        || rect.height <= 0.0
    {
        return None;
    }
    Some(ScreenRect {
        x: rect.x,
        y: rect.y,
        width: rect.width,
        height: rect.height,
    })
}

/// Typed native UI intents; the thin Swift shell never folds domain state, clamps rates, or builds genera.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum NativeIntent {
    /// Clicking the menu-bar icon ALWAYS immediately stops clicking and NEVER starts it.
    StopFromMenuBar,
    /// Real user click on the popup preview icon or status label toggles clicking on/off.
    ToggleFromPopup,
    /// Report updated CoreGraphics screen bounds for the open popup and menu-bar status item.
    UpdateUiSurfaces {
        /// Open popover bounds in CoreGraphics display coordinates, or `None` when closed.
        popup: Option<NativeScreenRect>,
        /// Menu-bar status item bounds in CoreGraphics display coordinates, or `None` when unavailable.
        status_item: Option<NativeScreenRect>,
    },
    /// Raw text committed from the `Clicks per sec:` numeric field; Rust parses, clamps, and formats.
    SetClicksPerSecInput {
        /// Unparsed string entered by the user.
        raw: String,
    },
    /// Raw floating-point value from the `Clicks per sec:` stepper; Rust clamps and rounds to tenths.
    SetClicksPerSecStepper {
        /// Stepper value in clicks per second.
        value: f64,
    },
    /// Enter interactive hotkey capture mode (`(press a key/combo to use)`).
    BeginHotkeyCapture,
    /// Live modifier key updates while capturing (`cmd`, `ctrl`, `shift`, `opt`, `fn_key`).
    UpdateHotkeyModifiers {
        /// Command key held.
        cmd: bool,
        /// Control key held.
        ctrl: bool,
        /// Shift key held.
        shift: bool,
        /// Option key held.
        opt: bool,
        /// Function / Globe key held.
        fn_key: bool,
    },
    /// Commit a captured non-modifier key or key combination.
    CommitHotkeyCapture {
        /// Command modifier.
        cmd: bool,
        /// Control modifier.
        ctrl: bool,
        /// Shift modifier.
        shift: bool,
        /// Option modifier.
        opt: bool,
        /// Function / Globe modifier.
        fn_key: bool,
        /// macOS virtual key code.
        key_code: u16,
        /// Canonical display label for the key.
        key_label: String,
    },
    /// Clear the hotkey to `None` (`(none)`) on click-away, focus loss, or Escape.
    ClearHotkeyCapture,
    /// Explicit prompting Accessibility permission request (ONLY on Install click).
    InstallAccessibility,
    /// Non-prompting Accessibility check when the dropdown menu opens.
    QueryAccessibility,
    /// Non-prompting Accessibility check when hovering over the menu-bar icon.
    InspectAccessibility,
    /// Open the read-only session log window.
    ShowLog,
    /// Dismiss the read-only session log window.
    CloseLog,
    /// Request opening the fixed product website (`https://ai2ac.info`).
    OpenInfo,
    /// Native workspace opened `https://ai2ac.info`.
    InfoOpened,
    /// Native workspace could not open `https://ai2ac.info`.
    InfoFailed,
    /// Request explicit shutdown and clean resource release.
    Quit,
    /// Report a native rendering fault through canonical errors.
    RendererFailed,
}

/// Startup failure surface across UniFFI.
#[derive(Debug, uniffi::Error)]
pub enum NativeHostError {
    /// Host failed before the single-owner runtime could bind its session.
    StartupFailed {
        /// Plain-English failure reason.
        message: String,
    },
}

impl std::fmt::Display for NativeHostError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StartupFailed { message } => f.write_str(message),
        }
    }
}

impl std::error::Error for NativeHostError {}

/// Single observation callback delivering Rust-projected text & flags maps (delta after attach) to Swift.
#[uniffi::export(callback_interface)]
pub trait NativeObserver: Send + Sync {
    /// Apply these maps on the main thread; never derive clicking state in Swift.
    fn observed(&self, text: HashMap<String, String>, flags: HashMap<String, bool>);
}

struct SinkState {
    ui: UiProjectionState,
    last_delivered: Option<Projection>,
    candidate_log: Option<(String, String, String)>,
}

struct HostSink {
    observer: Arc<dyn NativeObserver>,
    state: Mutex<SinkState>,
    uid: u32,
}

impl HostSink {
    /// Deliver an ephemeral popup sparkle delta over the single `NativeObserver` channel without journaling (`P:A:no_side_channels`).
    fn deliver_sparkle(&self, point: crate::contract::ScreenPoint) {
        let delta = self
            .state
            .lock()
            .expect("ui projection lock poisoned")
            .ui
            .next_sparkle_delta(point);
        self.observer.observed(delta.text, delta.flags);
    }

    /// Emit full projection on initial attach and changed-only delta keys on subsequent updates (`P:A:facts_not_state`).
    fn deliver_projection(&self) {
        let outgoing = {
            let mut guard = self.state.lock().expect("ui projection lock poisoned");
            let full = guard.ui.render();
            guard.ui.open_info = false;
            let payload = match &guard.last_delivered {
                None => full.clone(),
                Some(previous) => {
                    let mut delta = UiProjectionState::diff(previous, &full);
                    if full.flags.get("open_info") == Some(&true) {
                        delta.flags.insert("open_info".into(), true);
                    }
                    delta
                }
            };
            // Never persist transient `open_info: true` in baseline diff state.
            let mut stored = full;
            stored.flags.insert("open_info".into(), false);
            guard.last_delivered = Some(stored);
            payload
        };
        if !outgoing.text.is_empty() || !outgoing.flags.is_empty() {
            self.observer.observed(outgoing.text, outgoing.flags);
        }
    }
}

impl ObservationSink for HostSink {
    fn observed(&self, envelope: KvEnvelope) {
        if let Ok(Some(status)) = envelope.payload::<Clicking::Session::State::Update>() {
            self.state
                .lock()
                .expect("ui projection lock poisoned")
                .ui
                .apply_status(status);
            self.deliver_projection();
            return;
        }
        if let Ok(Some(presentation)) = envelope.payload::<Accessibility::Trust::State::Update>() {
            self.state
                .lock()
                .expect("ui projection lock poisoned")
                .ui
                .accessibility = presentation;
            self.deliver_projection();
            return;
        }
        if let Ok(Some(capture)) = envelope.payload::<Hotkey::Capture::State::Update>() {
            self.state
                .lock()
                .expect("ui projection lock poisoned")
                .ui
                .capture = capture;
            self.deliver_projection();
            return;
        }
        if let Ok(Some(location)) = envelope.payload::<Log::History::Location::Update>() {
            {
                let mut guard = self.state.lock().expect("ui projection lock poisoned");
                if let (Some(filename), Some((expected, display, full))) =
                    (location.filename, guard.candidate_log.clone())
                    && filename == expected
                {
                    guard.ui.hover_log_value = Some(display);
                    guard.ui.hover_log_path = Some(full);
                } else {
                    guard.ui.hover_log_value = None;
                    guard.ui.hover_log_path = None;
                }
            }
            self.deliver_projection();
            return;
        }
        if let Ok(Some(snapshot)) = envelope.payload::<Log::History::Snapshot::Update>() {
            let (text, flags) = log::render_log_snapshot(&snapshot, self.uid);
            self.observer.observed(text, flags);
            return;
        }
        if let Ok(Some(_)) = envelope.payload::<Ui::LogWindow::Close::End>() {
            let mut flags = HashMap::new();
            flags.insert("log_visible".into(), false);
            self.observer.observed(HashMap::new(), flags);
            return;
        }
        if let Ok(Some(_)) = envelope.payload::<Ui::Website::Open::Begin>() {
            self.state
                .lock()
                .expect("ui projection lock poisoned")
                .ui
                .open_info = true;
            self.deliver_projection();
            return;
        }
        if let Ok(Some(_)) = envelope.payload::<Clicking::Session::Quit::Begin>() {
            self.state
                .lock()
                .expect("ui projection lock poisoned")
                .ui
                .quitting = true;
            self.deliver_projection();
            return;
        }
        if let Ok(Some(_closed)) = envelope.payload::<Clicking::Session::Quit::End>() {
            let mut flags = HashMap::new();
            flags.insert("terminate".into(), true);
            self.observer.observed(HashMap::new(), flags);
            return;
        }
        if let Ok(Some(fault)) = envelope.payload::<Error::Log::Storage::Raise>() {
            {
                let mut guard = self.state.lock().expect("ui projection lock poisoned");
                guard.ui.hover_log_value = None;
                guard.ui.hover_log_path = None;
                guard.ui.apply_fault(&fault);
            }
            self.deliver_projection();
            return;
        }
        if let Ok(Some(fault)) = envelope
            .payload::<Error::Native::Click::Raise>()
            .transpose()
            .or_else(|| {
                envelope
                    .payload::<Error::Native::Hotkey::Raise>()
                    .transpose()
            })
            .or_else(|| {
                envelope
                    .payload::<Error::Native::Accessibility::Raise>()
                    .transpose()
            })
            .or_else(|| {
                envelope
                    .payload::<Error::Dispatch::Validation::Raise>()
                    .transpose()
            })
            .or_else(|| {
                envelope
                    .payload::<Error::Ipc::Protocol::Raise>()
                    .transpose()
            })
            .transpose()
        {
            self.state
                .lock()
                .expect("ui projection lock poisoned")
                .ui
                .apply_fault(&fault);
            self.deliver_projection();
        }
    }
}

fn format_hover_log(path: &Path) -> Option<(String, String, String)> {
    let name = path.file_name()?.to_str()?;
    let parent = path.parent()?.file_name()?.to_str()?;
    let full = path.to_str()?;
    Some((
        name.to_owned(),
        format!("…/{parent}/{name}"),
        full.to_owned(),
    ))
}

/// Owned single-session host instantiated once by `main.swift`.
#[derive(uniffi::Object)]
pub struct NativeHost {
    server: OwnerServer,
}

#[uniffi::export]
impl NativeHost {
    /// Start the single-owner runtime, attach observer BEFORE startup actions, and bind private IPC.
    #[uniffi::constructor]
    pub fn new(observer: Box<dyn NativeObserver>) -> Result<Arc<Self>, NativeHostError> {
        let directory = ai2autoclick_native::identity::runtime_directory().map_err(|fault| {
            NativeHostError::StartupFailed {
                message: fault.message,
            }
        })?;
        let location = for_current_user(directory);
        let uid = location.uid;
        let readable_path: Result<PathBuf, _> = ai2autoclick_native::identity::readable_log_path();
        let candidate_log = readable_path
            .as_ref()
            .ok()
            .and_then(|path| format_hover_log(path));
        let sink = Arc::new(HostSink {
            observer: Arc::from(observer),
            state: Mutex::new(SinkState {
                ui: UiProjectionState::default(),
                last_delivered: None,
                candidate_log,
            }),
            uid,
        });
        let mut deps = RuntimeDeps::system(None);
        let sparkle_sink = sink.clone();
        deps.sparkle_observer = Some(Arc::new(move |point| sparkle_sink.deliver_sparkle(point)));
        // Attach HostSink BEFORE startup actions emit so initial hotkey/startup faults are observed.
        let server = OwnerServer::bind_with_observer(location, readable_path, deps, Some(sink))
            .map_err(|error| NativeHostError::StartupFailed { message: error.0 })?;

        server
            .runtime()
            .registry()
            .emit::<Accessibility::Trust::Query::Begin>(Empty {});
        server
            .runtime()
            .registry()
            .emit::<Log::History::Locate::Begin>(Empty {});

        Ok(Arc::new(Self { server }))
    }

    /// Translate one typed Swift UI intent into canonical Actions on the single bus (zero side-channels).
    pub fn emit(&self, intent: NativeIntent) {
        let registry = self.server.runtime().registry();
        match intent {
            NativeIntent::StopFromMenuBar => {
                // Immediately halt the live click worker without waiting behind any queued Actions.
                self.server.runtime().emergency_stop();
                registry.emit::<Clicking::Session::Stop::Begin>(StopClickingRequest {
                    source: StopSource::MenuBar,
                });
            }
            NativeIntent::ToggleFromPopup => {
                registry.emit::<Clicking::Session::Toggle::Begin>(ToggleClickingRequest {
                    source: StartSource::Popup,
                });
            }
            NativeIntent::UpdateUiSurfaces { popup, status_item } => {
                registry.emit::<Ui::Surfaces::Bounds::Update>(UiSurfaces {
                    popup: sanitize_screen_rect(popup),
                    status_item: sanitize_screen_rect(status_item),
                });
            }
            NativeIntent::SetClicksPerSecInput { raw } => {
                registry.emit::<Clicking::Rate::Set::Begin>(ClickRateUpdate::RawText { raw });
            }
            NativeIntent::SetClicksPerSecStepper { value } => {
                registry
                    .emit::<Clicking::Rate::Set::Begin>(ClickRateUpdate::StepperValue { value });
            }
            NativeIntent::BeginHotkeyCapture => {
                registry.emit::<Hotkey::Capture::Shortcut::Begin>(Empty {});
            }
            NativeIntent::UpdateHotkeyModifiers {
                cmd,
                ctrl,
                shift,
                opt,
                fn_key,
            } => {
                registry.emit::<Hotkey::Capture::Shortcut::Progress>(ModifierFlags {
                    cmd,
                    ctrl,
                    shift,
                    opt,
                    fn_key,
                });
            }
            NativeIntent::CommitHotkeyCapture {
                cmd,
                ctrl,
                shift,
                opt,
                fn_key,
                key_code,
                key_label,
            } => {
                registry.emit::<Hotkey::Capture::Shortcut::End>(HotkeyCaptureOutcome::Committed {
                    hotkey: HotkeySpec {
                        cmd,
                        ctrl,
                        shift,
                        opt,
                        fn_key,
                        key_code,
                        key_label,
                    },
                });
            }
            NativeIntent::ClearHotkeyCapture => {
                registry.emit::<Hotkey::Capture::Shortcut::End>(HotkeyCaptureOutcome::Cleared);
            }
            NativeIntent::InstallAccessibility => {
                registry.emit::<Accessibility::Trust::Install::Begin>(Empty {});
            }
            NativeIntent::QueryAccessibility => {
                registry.emit::<Accessibility::Trust::Query::Begin>(Empty {});
            }
            NativeIntent::InspectAccessibility => {
                registry.emit::<Accessibility::Trust::Inspect::Begin>(Empty {});
            }
            NativeIntent::ShowLog => {
                registry.emit::<Log::History::Query::Begin>(Empty {});
            }
            NativeIntent::CloseLog => {
                registry.emit::<Ui::LogWindow::Close::End>(Empty {});
            }
            NativeIntent::OpenInfo => {
                registry.emit::<Ui::Website::Open::Begin>(Empty {});
            }
            NativeIntent::InfoOpened => {
                registry.emit::<Ui::Website::Open::End>(WebsiteCompletion { opened: true });
            }
            NativeIntent::InfoFailed => {
                registry.emit::<Ui::Website::Open::End>(WebsiteCompletion { opened: false });
            }
            NativeIntent::Quit => {
                self.server.runtime().emergency_stop();
                registry.emit::<Clicking::Session::Quit::Begin>(Empty {});
            }
            NativeIntent::RendererFailed => {
                registry.emit::<Error::Dispatch::Validation::Raise>(crate::contract::Fault::new(
                    "renderer_failed",
                    "Menu-bar view could not render the projected state.",
                    false,
                ));
            }
        }
    }
}
// end ffi.rs
