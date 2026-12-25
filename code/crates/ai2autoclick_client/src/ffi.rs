// ffi.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! UniFFI native intent/observation port and Rust-owned menu projection host.

use crate::{
    contract::{
        Accessibility, ClickRateUpdate, Clicking, Empty, Error, Hotkey, HotkeySpec, KvEnvelope,
        Log, ModifierFlags, ObservationSink, Projection, StopClickingRequest, StopSource, Ui,
        WebsiteCompletion,
    },
    ipc::{OwnerServer, for_current_user},
    projection::UiProjectionState,
    runtime::RuntimeDeps,
};
use std::{
    collections::HashMap,
    path::Path,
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

/// Typed native UI intents; the thin Swift shell never folds domain state or constructs genera.
#[derive(Clone, Debug, uniffi::Enum)]
pub enum NativeIntent {
    /// Clicking the menu-bar icon ALWAYS immediately stops clicking and NEVER starts it.
    StopFromMenuBar,
    /// Update the click rate in tenths (`0..=2000`; `0` pauses clicking).
    SetClicksPerSecTenths {
        /// Requested click rate in tenths of a click per second.
        tenths: u32,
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

/// Single observation callback delivering Rust-projected text & flags maps to Swift.
#[uniffi::export(callback_interface)]
pub trait NativeObserver: Send + Sync {
    /// Apply these maps on the main thread; never derive clicking state in Swift.
    fn observed(&self, text: HashMap<String, String>, flags: HashMap<String, bool>);
}

struct HostSink {
    observer: Arc<dyn NativeObserver>,
    state: Arc<Mutex<UiProjectionState>>,
    uid: u32,
}

impl HostSink {
    fn push_projection(&self, projection: Projection) {
        self.observer.observed(projection.text, projection.flags);
    }

    fn emit_current(&self) {
        let projection = {
            let mut guard = self.state.lock().expect("ui projection lock poisoned");
            let rendered = guard.render();
            guard.open_info = false;
            rendered
        };
        self.push_projection(projection);
    }
}

impl ObservationSink for HostSink {
    fn observed(&self, envelope: KvEnvelope) {
        if let Ok(Some(status)) = envelope.payload::<Clicking::Session::State::Update>() {
            {
                let mut guard = self.state.lock().expect("ui projection lock poisoned");
                guard.apply_status(status);
            }
            self.emit_current();
            return;
        }
        if let Ok(Some(presentation)) = envelope.payload::<Accessibility::Trust::State::Update>() {
            {
                let mut guard = self.state.lock().expect("ui projection lock poisoned");
                guard.accessibility = presentation;
            }
            self.emit_current();
            return;
        }
        if let Ok(Some(capture)) = envelope.payload::<Hotkey::Capture::State::Update>() {
            {
                let mut guard = self.state.lock().expect("ui projection lock poisoned");
                guard.capture = capture;
            }
            self.emit_current();
            return;
        }
        if let Ok(Some(snapshot)) = envelope.payload::<Log::History::Snapshot::Update>() {
            let (text, flags) = log::render_log_snapshot(&snapshot, self.uid);
            self.observer.observed(text, flags);
            return;
        }
        if let Ok(Some(_closed)) = envelope.payload::<Clicking::Session::Quit::End>() {
            let mut flags = HashMap::new();
            flags.insert("terminate".into(), true);
            self.observer.observed(HashMap::new(), flags);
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
            .transpose()
        {
            {
                let mut guard = self.state.lock().expect("ui projection lock poisoned");
                guard.apply_fault(&fault);
            }
            self.emit_current();
        }
    }
}

fn format_hover_log(path: &Path) -> Option<(String, String)> {
    let name = path.file_name()?.to_str()?;
    let parent = path.parent()?.file_name()?.to_str()?;
    let full = path.to_str()?;
    Some((format!("…/{parent}/{name}"), full.to_owned()))
}

/// Owned single-session host instantiated once by `main.swift`.
#[derive(uniffi::Object)]
pub struct NativeHost {
    server: OwnerServer,
    sink: Arc<HostSink>,
}

#[uniffi::export]
impl NativeHost {
    /// Start the single-owner runtime, private IPC socket, and initial UI projection.
    #[uniffi::constructor]
    pub fn new(observer: Box<dyn NativeObserver>) -> Result<Arc<Self>, NativeHostError> {
        let directory = ai2autoclick_native::identity::runtime_directory().map_err(|fault| {
            NativeHostError::StartupFailed {
                message: fault.message,
            }
        })?;
        let location = for_current_user(directory);
        let uid = location.uid;
        let readable_path = ai2autoclick_native::identity::readable_log_path();
        let hover_log = readable_path
            .as_ref()
            .ok()
            .and_then(|path| format_hover_log(path));
        let deps = RuntimeDeps::system(None);
        let server = OwnerServer::bind(location, readable_path, deps)
            .map_err(|error| NativeHostError::StartupFailed { message: error.0 })?;

        let mut initial = UiProjectionState::default();
        if let Some((display, full)) = hover_log {
            initial.hover_log_value = Some(display);
            initial.hover_log_path = Some(full);
        }
        let sink = Arc::new(HostSink {
            observer: Arc::from(observer),
            state: Arc::new(Mutex::new(initial)),
            uid,
        });
        server.runtime().registry().observe(sink.clone());
        // Query non-prompting Accessibility trust once at startup and project initial UI.
        server
            .runtime()
            .registry()
            .emit::<Accessibility::Trust::Query::Begin>(Empty {});
        server
            .runtime()
            .registry()
            .emit::<Log::History::Locate::Begin>(Empty {});

        Ok(Arc::new(Self { server, sink }))
    }

    /// Translate one typed Swift UI intent into canonical Actions on the single bus.
    pub fn emit(&self, intent: NativeIntent) {
        let registry = self.server.runtime().registry();
        match intent {
            NativeIntent::StopFromMenuBar => {
                registry.emit::<Clicking::Session::Stop::Begin>(StopClickingRequest {
                    source: StopSource::MenuBar,
                });
            }
            NativeIntent::SetClicksPerSecTenths { tenths } => {
                registry.emit::<Clicking::Rate::Set::Begin>(ClickRateUpdate {
                    clicks_per_sec_tenths: tenths,
                    clamp: true,
                });
            }
            NativeIntent::BeginHotkeyCapture => {
                registry.emit::<Hotkey::Capture::Mode::Begin>(Empty {});
            }
            NativeIntent::UpdateHotkeyModifiers {
                cmd,
                ctrl,
                shift,
                opt,
                fn_key,
            } => {
                registry.emit::<Hotkey::Capture::Modifiers::Update>(ModifierFlags {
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
                registry.emit::<Hotkey::Capture::Commit::End>(HotkeySpec {
                    cmd,
                    ctrl,
                    shift,
                    opt,
                    fn_key,
                    key_code,
                    key_label,
                });
            }
            NativeIntent::ClearHotkeyCapture => {
                registry.emit::<Hotkey::Capture::Clear::End>(Empty {});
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
                let mut flags = HashMap::new();
                flags.insert("log_visible".into(), false);
                self.sink.observer.observed(HashMap::new(), flags);
            }
            NativeIntent::OpenInfo => {
                registry.emit::<Ui::Website::Open::Begin>(Empty {});
                {
                    let mut guard = self.sink.state.lock().expect("ui projection lock poisoned");
                    guard.open_info = true;
                }
                self.sink.emit_current();
            }
            NativeIntent::InfoOpened => {
                registry.emit::<Ui::Website::Open::End>(WebsiteCompletion { opened: true });
            }
            NativeIntent::InfoFailed => {
                registry.emit::<Ui::Website::Open::End>(WebsiteCompletion { opened: false });
            }
            NativeIntent::Quit => {
                {
                    let mut guard = self.sink.state.lock().expect("ui projection lock poisoned");
                    guard.quitting = true;
                }
                self.sink.emit_current();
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
