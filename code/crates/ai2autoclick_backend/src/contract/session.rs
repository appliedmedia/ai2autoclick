// session.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Request settlement, click control sources, and injected local-owner locations.

use super::{Action, CorrelationId, EntityId, Fault, Status};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Valid sources that are allowed to start clicking (never MenuBar).
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StartSource {
    /// Global keyboard shortcut pressed by the user.
    Hotkey,
    /// Explicit `turn_on` tool call over MCP.
    Mcp,
}

/// Valid sources that may stop clicking (menu-bar icon click always stops, never starts).
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum StopSource {
    /// Global keyboard shortcut pressed by the user.
    Hotkey,
    /// Clicking the menu-bar status icon immediately stops clicking.
    MenuBar,
    /// Explicit `turn_off` tool call over MCP.
    Mcp,
    /// Owner application quit sequence.
    Quit,
}

/// Request to start clicking, optionally updating the click rate atomically.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StartClickingRequest {
    /// Origin of the start command; MenuBar is unrepresentable here by design.
    pub source: StartSource,
    /// Optional click rate override in tenths of a click per second (`0..=2000`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clicks_per_sec_tenths: Option<u32>,
}

/// Request to stop clicking immediately.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct StopClickingRequest {
    /// Origin of the stop command.
    pub source: StopSource,
}

/// Request to toggle clicking from the global hotkey (never from the menu-bar icon).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ToggleClickingRequest {
    /// Origin of the toggle command; only Hotkey can start via toggle.
    pub source: StartSource,
}

/// Request to change the click rate in tenths of a click per second.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ClickRateUpdate {
    /// Requested rate in tenths of a click per second (`0..=2000`; `0` pauses clicking).
    pub clicks_per_sec_tenths: u32,
    /// When true (UI controls), clamp out-of-range values; when false (MCP), reject with a fault.
    #[serde(default)]
    pub clamp: bool,
}

/// Observed outcome of a click rate update.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ClickRateOutcome {
    /// Active click rate in tenths of a click per second after applying the update.
    pub clicks_per_sec_tenths: u32,
}

/// Observed synthetic click emission progress.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ClickEmitted {
    /// Cumulative click count within this owner session.
    pub click_count: u64,
    /// Monotonic timestamp in milliseconds when the click was emitted.
    pub monotonic_ms: u64,
}

/// The canonical eventual control result; emit never returns this value.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ControlResult {
    /// Last independently observed state, absent only before an owner is available.
    pub status: Option<Status>,
    /// Explicit failure; presence is the MCP `isError` condition.
    pub error: Option<Fault>,
}

/// One terminal outcome for a request, delivered as an ordinary logged event.
#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Settlement {
    /// Opaque bus request identity, not a stored entity or route.
    pub correlation: CorrelationId,
    /// Eventual observed result.
    pub result: ControlResult,
}

/// Closing is permanent for this owner; this event proves explicit shutdown cleanup.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct OwnerClosed {
    /// Owner lifetime whose admission fence remains closed.
    pub session_id: EntityId,
    /// Latest converged Off revision.
    pub revision: u64,
}

/// Transport disconnection releases notification state, never admitted physical intent.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Abandoned {
    /// At most the peer's 32 outstanding requests.
    pub correlations: Vec<CorrelationId>,
}

/// Marker trait for remote controls permitted across the private IPC socket.
pub trait OwnerControl: Action {}

/// Native-injected login-session location; deliberately not serializable into logs.
#[derive(Clone, Debug)]
pub struct OwnerLocation {
    /// Absolute canonical directory supplied by native identity discovery.
    pub directory: PathBuf,
    /// Expected effective same-user UID, checked against the actual OS peer.
    pub uid: u32,
}
// end session.rs
