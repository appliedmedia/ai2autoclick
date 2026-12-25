// corners.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Permission-aware native input capability, separate from idle-cancellation evidence.

use super::{Apply, EntityId, Fault};
use serde::{Deserialize, Serialize};

/// Current basic owner admission, also required before optional corner activation.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CornerAuthorization {
    /// Ordered owner projection; older deliveries cannot restore authorization.
    pub revision: u64,
    /// Exact current On acquisition, including its internal activation-pending phase.
    ///
    /// Absent for other pending work, Off, source faults and shutdown.
    pub request: Option<Apply>,
}

/// Optional source denial, activation failure or loss, independently of basic assertions.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CornerLoss {
    /// Physical optional-filter installation; absent if no source could be installed.
    pub installation_id: Option<EntityId>,
    /// Acquisition whose corner protection is no longer available.
    pub request: Apply,
    /// Actual failed permission, configuration or native-source condition.
    pub fault: Fault,
}

/// Owner-validated optional capability projection, separate from basic protection truth.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CornerStatus {
    /// Current optional limitation; absent after cleanup or replacement acquisition.
    pub fault: Option<Fault>,
}

/// An actual original pointer event was deflected, not a cancelled sleep token.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CornerFiltered {
    /// Current authorized acquisition.
    pub request: Apply,
    /// Position in the validated corner configuration, without input coordinates.
    pub corner: u8,
}

/// Latest user preference plus current confirmed basic admission for optional-only work.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CornerPreference {
    /// Owner corner-control revision; queued superseded preferences cannot run.
    pub revision: u64,
    /// Whether optional corner filtering is requested, never a basic power setter.
    pub enabled: bool,
    /// An absent acquisition updates preference only and cannot install filtering.
    pub authorization: CornerAuthorization,
}

/// Native reconciliation outcome, not permission or basic assertion convergence.
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CornerConfigured {
    /// The preference and acquisition actually reconciled.
    pub preference: CornerPreference,
    /// Actual physical filter identity, if retained.
    pub installation_id: Option<EntityId>,
    /// Whether that current filter is armed.
    pub ready: bool,
    /// Named optional failure, dispatched before this observation.
    pub fault: Option<Fault>,
}

// end corners.rs
