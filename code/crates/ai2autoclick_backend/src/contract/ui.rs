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

/// Point in macOS CoreGraphics global display coordinates (primary screen top-left origin).
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ScreenPoint {
    /// Horizontal coordinate in CoreGraphics display points.
    pub x: f64,
    /// Vertical coordinate in CoreGraphics display points.
    pub y: f64,
}

/// Axis-aligned rectangle in macOS CoreGraphics global display coordinates.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ScreenRect {
    /// Left edge in CoreGraphics display points.
    pub x: f64,
    /// Top edge in CoreGraphics display points.
    pub y: f64,
    /// Width in display points; must be finite and strictly positive to contain any point.
    pub width: f64,
    /// Height in display points; must be finite and strictly positive to contain any point.
    pub height: f64,
}

impl ScreenRect {
    /// Return true iff all coordinates are finite, width and height are positive, and `point` is inside.
    pub fn contains(&self, point: ScreenPoint) -> bool {
        if !self.x.is_finite()
            || !self.y.is_finite()
            || !self.width.is_finite()
            || !self.height.is_finite()
            || !point.x.is_finite()
            || !point.y.is_finite()
            || self.width <= 0.0
            || self.height <= 0.0
        {
            return false;
        }
        point.x >= self.x
            && point.x <= self.x + self.width
            && point.y >= self.y
            && point.y <= self.y + self.height
    }
}

/// CoreGraphics global screen bounds of AI2AutoClick's own UI surfaces excluded from synthetic clicks.
#[derive(Clone, Copy, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct UiSurfaces {
    /// Open popover window bounds in CoreGraphics coordinates, or `None` when closed.
    pub popup: Option<ScreenRect>,
    /// Menu-bar status item bounds in CoreGraphics coordinates, or `None` when unavailable.
    pub status_item: Option<ScreenRect>,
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
