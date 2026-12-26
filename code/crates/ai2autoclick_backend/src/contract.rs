// contract.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Canonical serializable projections and strict 4-segment `Area:Thing:Operation:Moment` Actions.

use serde::{Deserialize, Serialize};
use std::time::Duration;

#[allow(non_snake_case)]
#[path = "contract/ui.rs"]
pub mod UiTypes;
mod hotkey;
mod identity;
mod journal;
mod registry;
mod session;

pub use UiTypes::{
    AccessibilityPresentation, Projection, ScreenPoint, ScreenRect, UiSurfaces, WebsiteCompletion,
};
pub use hotkey::{
    HotkeyCaptureOutcome, HotkeyCapturePresentation, HotkeyConfigured, HotkeySpec, HotkeyUpdate,
    ModifierFlags,
};
pub use identity::{EntityId, IdGeneration};
pub use journal::{ActionJournal, JournalAppend, JournalEntry, JournalHistory, LOG_MEMORY_LIMIT};
pub use registry::{
    Action, CorrelationId, Emitter, KvEnvelope, ObservationSink, PreparedAction,
    ReadableLogFormatter, Registry, RegistryBuilder, StartupError, Subscription, WeakEmitter,
};
pub use session::{
    ClickEmitted, ClickRateOutcome, ClickRateUpdate, ControlResult, OwnerClosed, OwnerControl,
    OwnerLocation, Settlement, StartClickingRequest, StartSource, StopClickingRequest, StopSource,
    ToggleClickingRequest,
};

/// Maximum click rate in tenths of a click per second (`200.0` clicks/sec).
pub const MAX_CLICKS_PER_SEC_TENTHS: u32 = 2000;
/// Default startup click rate in tenths of a click per second (`1.0` clicks/sec).
pub const DEFAULT_CLICKS_PER_SEC_TENTHS: u32 = 10;
/// CoreGraphics `kCGEventSourceUserData` tag (`"AI2ACKLK"`) stamped onto every synthetic click.
pub const SYNTHETIC_CLICK_USER_DATA: i64 = 0x4149_3241_434B_4C4B;
/// Fixed public product website URL.
pub const WEBSITE_URL: &str = "https://ai2ac.info";

/// Compile-time and runtime check enforcing `P:ID:genus_form` Moment leaf words.
pub const fn is_valid_moment(name: &str) -> bool {
    let bytes = name.as_bytes();
    eq_bytes(bytes, b"Begin")
        || eq_bytes(bytes, b"Progress")
        || eq_bytes(bytes, b"End")
        || eq_bytes(bytes, b"Update")
        || eq_bytes(bytes, b"Raise")
}

const fn eq_bytes(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// Format tenths of a click per second as canonical `x.y` text (e.g. `"10.0"`).
pub fn format_clicks_per_sec(tenths: u32) -> String {
    format!("{}.{}", tenths / 10, tenths % 10)
}

/// Convert tenths of a click per second into exact floating-point clicks/sec.
pub fn clicks_per_sec_value(tenths: u32) -> f64 {
    f64::from(tenths) / 10.0
}

/// Compute the exact inter-click interval, or `None` when paused at `0.0` clicks/sec.
pub fn interval_for_rate(tenths: u32) -> Option<Duration> {
    if tenths == 0 {
        None
    } else {
        Some(Duration::from_nanos(10_000_000_000u64 / u64::from(tenths)))
    }
}

/// Validate and convert an MCP `clicks_per_sec` float (`0.0..=200.0`) into tenths (`0..=2000`).
pub fn parse_mcp_clicks_per_sec(value: f64) -> Result<u32, Fault> {
    if !value.is_finite() || !(0.0..=200.0).contains(&value) {
        return Err(Fault::new(
            "invalid_click_rate",
            "clicks_per_sec must be between 0.0 and 200.0.",
            true,
        ));
    }
    let tenths = (value * 10.0).round();
    if !(0.0..=f64::from(MAX_CLICKS_PER_SEC_TENTHS)).contains(&tenths) {
        return Err(Fault::new(
            "invalid_click_rate",
            "clicks_per_sec must be between 0.0 and 200.0.",
            true,
        ));
    }
    Ok(tenths as u32)
}

/// Clamp and round a thin-UI stepper clicks/sec float into tenths (`0..=2000`).
pub fn clamp_stepper_rate_tenths(value: f64) -> u32 {
    if !value.is_finite() {
        return 0;
    }
    let clamped = value.clamp(0.0, 200.0);
    (clamped * 10.0).round() as u32
}

/// Parse, clamp, and round a raw UI rate text field string into tenths (`0..=2000`), preserving fallback on unparseable input.
pub fn parse_ui_click_rate_input(raw: &str, fallback_tenths: u32) -> u32 {
    let trimmed = raw.trim();
    match trimmed.parse::<f64>() {
        Ok(value) if value.is_finite() => clamp_stepper_rate_tenths(value),
        _ => fallback_tenths.min(MAX_CLICKS_PER_SEC_TENTHS),
    }
}

/// Parse a canonical build version string (`vYYYY.MM.DD (N)`) into its `P:ID:genus_form` `build-id` (`30000 + N`).
pub fn parse_build_id(version: &str) -> u32 {
    let revision = version
        .rsplit_once('(')
        .and_then(|(_, rest)| rest.strip_suffix(')'))
        .and_then(|digits| digits.parse::<u32>().ok())
        .filter(|&rev| (1..=9999).contains(&rev))
        .unwrap_or(0);
    30000 + revision
}

/// Observed auto-clicking status, never a speculative acknowledgement of requested intent.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[cfg_attr(feature = "mcp-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct Status {
    /// True only while actively clicking with Accessibility confirmed; false when idle; `None` when unknown/error.
    pub is_on: Option<bool>,
    /// Latest admitted user or MCP intent.
    pub desired_on: bool,
    /// Observed clicking phase.
    pub state: State,
    /// Monotonic projection revision within one owner session.
    pub revision: u64,
    /// Entity identity of the active clicking session, if any.
    pub operation_id: Option<String>,
    /// Configured click rate in tenths of a click per second (`0..=2000`).
    pub clicks_per_sec_tenths: u32,
    /// Configured click rate in clicks per second (`0.0..=200.0`).
    pub clicks_per_sec: f64,
    /// Fixed maximum click rate in tenths (`2000`).
    pub max_clicks_per_sec_tenths: u32,
    /// Active global on/off hotkey, or `None` when cleared.
    pub hotkey: Option<HotkeySpec>,
    /// Observed macOS Accessibility trust, or `None` until queried.
    pub accessibility_trusted: Option<bool>,
    /// Total synthetic clicks emitted during this owner session.
    pub click_count: u64,
}

impl Status {
    /// A newly created owner always starts Off with the default rate and default hotkey.
    pub fn off() -> Self {
        Self {
            is_on: Some(false),
            desired_on: false,
            state: State::Off,
            revision: 0,
            operation_id: None,
            clicks_per_sec_tenths: DEFAULT_CLICKS_PER_SEC_TENTHS,
            clicks_per_sec: clicks_per_sec_value(DEFAULT_CLICKS_PER_SEC_TENTHS),
            max_clicks_per_sec_tenths: MAX_CLICKS_PER_SEC_TENTHS,
            hotkey: Some(HotkeySpec::default_hotkey()),
            accessibility_trusted: None,
            click_count: 0,
        }
    }
}

/// The UI renders these phases without deriving clicking state itself.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "mcp-schema", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum State {
    /// Idle; zero synthetic clicks emitted.
    Off,
    /// Active clicking session with Accessibility confirmed.
    On,
    /// Transition in progress.
    Pending,
    /// An explicit fault prevents clicking.
    Error,
}

/// Empty object used by parameterless typed controls, never a positional verb argument.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Empty {}

/// Canonical error payload; only framework emission fills the triggering genus.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Fault {
    /// Stable machine-readable fault code.
    pub fault_code: String,
    /// Short, non-sensitive message for observers.
    pub message: String,
    /// Whether retry or continued operation is possible.
    pub recoverable: bool,
    /// Original failed action, populated by the dispatch framework when triggered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub failed_genus: Option<String>,
}

impl Fault {
    /// Construct a source-less error; an emitter attaches triggering correlation.
    pub fn new(code: &str, message: &str, recoverable: bool) -> Self {
        Self {
            fault_code: code.into(),
            message: message.into(),
            recoverable,
            failed_genus: None,
        }
    }
}

/// Identity and committed extent of one owner run's readable log file.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReadableLog {
    /// Absolute path of the owner-only file.
    pub path: String,
    /// Complete byte prefix available when the owner handled the query.
    pub bytes: u64,
    /// File device, paired with the inode to verify the same run on open.
    pub device: u64,
    /// File inode, paired with the device to verify the same run on open.
    pub inode: u64,
}

/// Native log-open result. The readable bytes stay in the file.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LogSnapshot {
    /// A failed append is never presented as a healthy log.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub storage_error: Option<Fault>,
    /// Verified readable file for this run, never a replay source.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub readable: Option<ReadableLog>,
}

/// Verified filename for this run, without its private parent path.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct LogLocation {
    /// Absent when no verified readable log file is available.
    pub filename: Option<String>,
}

/// Enforce `P:ID:genus_form` at compile time: only `Begin`, `Progress`, `End`, `Update`, `Raise`.
macro_rules! action {
    ($name:ident, $payload:ty, $command:expr) => {
        const _: () = assert!(
            crate::contract::is_valid_moment(stringify!($name)),
            "Action leaf must be one of: Begin, Progress, End, Update, Raise"
        );
        #[doc = concat!("Typed identity for the ", stringify!($name), " action moment.")]
        #[derive(Clone, Copy, Debug)]
        pub struct $name;
        impl crate::contract::registry::sealed::Sealed for $name {}
        impl crate::contract::Action for $name {
            type Payload = $payload;
            const COMMAND: bool = $command;
        }
    };
}

/// Enforce `P:A:error_dispatch` at compile time: Error leaves must be `Raise`.
macro_rules! error_action {
    ($name:ident) => {
        const _: () = assert!(
            crate::contract::eq_bytes(stringify!($name).as_bytes(), b"Raise"),
            "Error actions must use the Raise moment leaf"
        );
        action!($name, super::super::super::Fault, false);
    };
}

/// Clicking domain Actions (`Clicking:<Thing>:<Operation>:<Moment>`).
#[allow(non_snake_case)]
pub mod Clicking {
    /// Clicking session lifecycle, queries, and request settlement.
    pub mod Session {
        /// Start clicking (permitted ONLY from Hotkey, Popup, or MCP; never MenuBar).
        pub mod Start {
            action!(Begin, super::super::super::StartClickingRequest, true);
        }
        /// Stop clicking immediately (Hotkey, Popup, MenuBar icon click, MCP, or Quit).
        pub mod Stop {
            action!(Begin, super::super::super::StopClickingRequest, true);
        }
        /// Toggle clicking via the global hotkey or popup controls (never from MenuBar).
        pub mod Toggle {
            action!(Begin, super::super::super::ToggleClickingRequest, true);
        }
        /// Query current observed clicking status.
        pub mod Query {
            action!(Begin, super::super::super::Empty, true);
        }
        /// Request explicit shutdown and zero active clicking.
        pub mod Quit {
            action!(Begin, super::super::super::Empty, true);
            action!(End, super::super::super::OwnerClosed, false);
        }
        /// Observed clicking status transitions.
        pub mod State {
            action!(Update, super::super::super::Status, false);
        }
        /// Observed clicking status snapshot replies.
        pub mod Snapshot {
            action!(Update, super::super::super::Status, false);
        }
        /// Terminal request settlement.
        pub mod Request {
            action!(End, super::super::super::Settlement, false);
        }
    }

    /// Click rate configuration (`0..=2000` tenths; `0` pauses clicking).
    pub mod Rate {
        /// Set the active click rate.
        pub mod Set {
            action!(Begin, super::super::super::ClickRateUpdate, true);
            action!(End, super::super::super::ClickRateOutcome, false);
        }
    }

    /// Synthetic mouse click emission summaries (throttled / on stop, never per-click fsync).
    pub mod Emitter {
        /// Observed synthetic click count advances.
        pub mod Click {
            action!(Progress, super::super::super::ClickEmitted, false);
        }
    }
}

impl OwnerControl for Clicking::Session::Query::Begin {}
impl OwnerControl for Clicking::Session::Start::Begin {}
impl OwnerControl for Clicking::Session::Stop::Begin {}
impl OwnerControl for Clicking::Rate::Set::Begin {}

/// Global hotkey and interactive capture Actions (`Hotkey:<Thing>:<Operation>:<Moment>`).
#[allow(non_snake_case)]
pub mod Hotkey {
    /// Global shortcut registration and triggers.
    pub mod Shortcut {
        /// Configure or clear the native global shortcut.
        pub mod Configure {
            action!(Begin, super::super::super::HotkeyUpdate, true);
            action!(End, super::super::super::HotkeyConfigured, false);
        }
        /// Observed native global hotkey trigger.
        pub mod Trigger {
            action!(Update, super::super::super::Empty, false);
        }
    }

    /// Interactive hotkey capture button lifecycle (one Operation word `Shortcut` per `P:ID:genus_form`).
    pub mod Capture {
        /// Enter capture (`Begin`), observe held modifiers (`Progress`), and finish with Committed or Cleared (`End`).
        pub mod Shortcut {
            action!(Begin, super::super::super::Empty, true);
            action!(Progress, super::super::super::ModifierFlags, true);
            action!(End, super::super::super::HotkeyCaptureOutcome, true);
        }
        /// Projected capture state for UI rendering.
        pub mod State {
            action!(
                Update,
                super::super::super::HotkeyCapturePresentation,
                false
            );
        }
    }
}

/// macOS Accessibility trust Actions (`Accessibility:<Thing>:<Operation>:<Moment>`).
#[allow(non_snake_case)]
pub mod Accessibility {
    /// Accessibility trust inspection and explicit prompt installation.
    pub mod Trust {
        /// Non-prompting trust check on menu open.
        pub mod Query {
            action!(Begin, super::super::super::Empty, true);
        }
        /// Non-prompting trust check on hover.
        pub mod Inspect {
            action!(Begin, super::super::super::Empty, true);
        }
        /// Observed trust presentation update.
        pub mod State {
            action!(
                Update,
                super::super::super::AccessibilityPresentation,
                false
            );
        }
        /// Explicit prompting request ONLY on user clicking Install.
        pub mod Install {
            action!(Begin, super::super::super::Empty, true);
            action!(End, super::super::super::Empty, false);
        }
    }
}

/// Auxiliary UI lifecycle Actions (`Ui:<Thing>:<Operation>:<Moment>`).
#[allow(non_snake_case)]
pub mod Ui {
    /// Explicit user-requested product website opening (`https://ai2ac.info`).
    pub mod Website {
        /// Open the fixed product website.
        pub mod Open {
            action!(Begin, super::super::super::Empty, false);
            action!(End, super::super::super::WebsiteCompletion, false);
        }
    }
    /// Auxiliary read-only log window lifecycle.
    pub mod LogWindow {
        /// The native read-only log window was dismissed.
        pub mod Close {
            action!(End, super::super::super::Empty, false);
        }
    }
    /// CoreGraphics screen bounds of native UI surfaces excluded from synthetic clicking.
    pub mod Surfaces {
        /// Update active popup and menu-bar status item bounds.
        pub mod Bounds {
            action!(Update, super::super::super::UiSurfaces, true);
        }
    }
    /// Visual sparkle feedback inside the open popup when a synthetic click is skipped over it.
    pub mod Popup {
        /// Emit a sparkle burst at the skipped CoreGraphics cursor location.
        pub mod Sparkle {
            action!(Update, super::super::super::ScreenPoint, false);
        }
    }
}

/// Native diagnostic log Actions (`Log:<Thing>:<Operation>:<Moment>`).
#[allow(non_snake_case)]
pub mod Log {
    /// Read-only current-owner diagnostic history.
    pub mod History {
        /// Query the verified readable log descriptor.
        pub mod Query {
            action!(Begin, super::super::super::Empty, true);
        }
        /// Observed readable log descriptor.
        pub mod Snapshot {
            action!(Update, super::super::super::LogSnapshot, false);
        }
        /// Locate the verified log filename without exposing its private parent path.
        pub mod Locate {
            action!(Begin, super::super::super::Empty, true);
        }
        /// Observed verified log filename.
        pub mod Location {
            action!(Update, super::super::super::LogLocation, false);
        }
    }
}

/// Canonical error Actions (`Error:<Area>:<Fault>:Raise`).
#[allow(non_snake_case)]
pub mod Error {
    /// Native OS seam faults.
    pub mod Native {
        /// Synthetic mouse click faults.
        pub mod Click {
            error_action!(Raise);
        }
        /// Global hotkey registration faults.
        pub mod Hotkey {
            error_action!(Raise);
        }
        /// Accessibility trust check or prompt faults.
        pub mod Accessibility {
            error_action!(Raise);
        }
    }
    /// Invalid envelopes and handler faults.
    pub mod Dispatch {
        /// Bus validation failures.
        pub mod Validation {
            error_action!(Raise);
        }
    }
    /// Local Unix socket IPC faults.
    pub mod Ipc {
        /// Framing, peer, and protocol faults.
        pub mod Protocol {
            error_action!(Raise);
        }
    }
    /// Durable journal and readable log faults.
    pub mod Log {
        /// Append, scan, or file-safety faults.
        pub mod Storage {
            error_action!(Raise);
        }
    }
}
// end contract.rs
