// ui.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Rendering-only native menu observations; never a mirrored domain-state schema.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Canonical render attributes consumed by the generated native seam.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Projection {
    /// Rust-owned strings and resource names; the Swift shell only lays them out.
    pub text: HashMap<String, String>,
    /// Rendering instructions, never optimistic clicking state.
    pub flags: HashMap<String, bool>,
}

/// Native completion of the already logged website-opening effect.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct WebsiteCompletion {
    /// True only when the native workspace accepted the fixed product URL.
    pub opened: bool,
}

/// Observed macOS Accessibility trust state projected to the menu UI.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct AccessibilityPresentation {
    /// Monotonic update counter within the owner session.
    pub revision: u64,
    /// Fresh non-prompting OS Accessibility truth; `None` until queried.
    pub trusted: Option<bool>,
}
// end ui.rs
