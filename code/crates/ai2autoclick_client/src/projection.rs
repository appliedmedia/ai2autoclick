// projection.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Rust-owned UI text/flag projection and changed-section delta diffing (`P:A:facts_not_state`).

use crate::{
    build_info,
    contract::{
        AccessibilityPresentation, Fault, HotkeyCapturePresentation, HotkeySpec, Projection,
        ScreenPoint, State, Status, WEBSITE_URL, format_clicks_per_sec,
    },
};
use std::collections::HashMap;

/// Tooltip explaining the click rate range, precision, and zero pause semantics.
pub const RATE_TOOLTIP: &str = "0.0–200.0 clicks per second (0.1 increments; 0.0 pauses clicking)";

/// Canonical UI state folded strictly inside Rust and projected as plain text + flags maps.
#[derive(Clone, Debug)]
pub struct UiProjectionState {
    /// Latest observed clicking status.
    pub status: Status,
    /// Latest observed Accessibility trust state.
    pub accessibility: AccessibilityPresentation,
    /// Latest hotkey capture presentation.
    pub capture: HotkeyCapturePresentation,
    /// Latest user-safe error text, empty when clear.
    pub error: String,
    /// True once Quit has been requested.
    pub quitting: bool,
    /// True when the fixed product website should be opened by the native workspace.
    pub open_info: bool,
    /// Optional truncated hover display for the verified readable log path.
    pub hover_log_value: Option<String>,
    /// Optional full path tooltip for the verified readable log file.
    pub hover_log_path: Option<String>,
    /// Compiled product version string (`vYYYY.MM.DD (N)` or `"Development"`).
    pub version: String,
    /// Monotonic sequence number for compact popup sparkle delta projections.
    sparkle_seq: u64,
}

impl Default for UiProjectionState {
    fn default() -> Self {
        let status = Status::off();
        Self {
            capture: HotkeyCapturePresentation {
                capturing: false,
                held_modifiers: Default::default(),
                active_hotkey: status.hotkey.clone(),
            },
            status,
            accessibility: AccessibilityPresentation::default(),
            error: String::new(),
            quitting: false,
            open_info: false,
            hover_log_value: None,
            hover_log_path: None,
            version: build_info::VERSION.into(),
            sparkle_seq: 0,
        }
    }
}

impl UiProjectionState {
    /// Emit a compact changed-only sparkle delta (`sparkle_x`, `sparkle_y`, `sparkle_seq`) without full state.
    pub fn next_sparkle_delta(&mut self, point: ScreenPoint) -> Projection {
        self.sparkle_seq = self.sparkle_seq.wrapping_add(1);
        let mut text = HashMap::with_capacity(3);
        text.insert("sparkle_x".into(), format!("{:.2}", point.x));
        text.insert("sparkle_y".into(), format!("{:.2}", point.y));
        text.insert("sparkle_seq".into(), self.sparkle_seq.to_string());
        Projection {
            text,
            flags: HashMap::new(),
        }
    }
    /// Update status from a canonical owner update; clears stale errors once healthy.
    pub fn apply_status(&mut self, status: Status) {
        if status.state != State::Error {
            self.error.clear();
        }
        self.capture.active_hotkey = status.hotkey.clone();
        if let Some(trusted) = status.accessibility_trusted {
            self.accessibility.trusted = Some(trusted);
        }
        self.status = status;
    }

    /// Record a safe user-facing error from a canonical `Error::*::Raise` event.
    pub fn apply_fault(&mut self, fault: &Fault) {
        self.error = fault.message.clone();
    }

    /// Compute only the changed keys between `previous` and `next` for `P:A:facts_not_state` delta delivery.
    pub fn diff(previous: &Projection, next: &Projection) -> Projection {
        let mut text = HashMap::new();
        for (key, value) in &next.text {
            if previous.text.get(key) != Some(value) {
                text.insert(key.clone(), value.clone());
            }
        }
        for key in previous.text.keys() {
            if !next.text.contains_key(key) {
                text.insert(key.clone(), String::new());
            }
        }
        let mut flags = HashMap::new();
        for (key, value) in &next.flags {
            if previous.flags.get(key) != Some(value) {
                flags.insert(key.clone(), *value);
            }
        }
        Projection { text, flags }
    }

    /// Render the complete text + flags projection consumed by `MenuBarController.swift`.
    pub fn render(&self) -> Projection {
        let mut text = HashMap::new();
        let mut flags = HashMap::new();

        let (icon_asset, preview_asset, status_text, hover_clicking_value) = match self.status.state
        {
            State::On if self.status.is_on == Some(true) => (
                "menu-on",
                "preview-on",
                if self.status.clicks_per_sec_tenths == 0 {
                    "Clicking: Paused (0.0/s)".to_owned()
                } else {
                    format!(
                        "Clicking: On ({}/s)",
                        format_clicks_per_sec(self.status.clicks_per_sec_tenths)
                    )
                },
                "On".to_owned(),
            ),
            State::Pending => (
                "menu-off",
                "preview-off",
                "Clicking: Pending".to_owned(),
                "Pending".to_owned(),
            ),
            State::Error => {
                let hover = if self.error.is_empty() {
                    "Error".to_owned()
                } else {
                    format!("Error — {}", self.error)
                };
                (
                    "menu-error",
                    "preview-error",
                    "Clicking: Error".to_owned(),
                    hover,
                )
            }
            _ => (
                "menu-off",
                "preview-off",
                "Clicking: Off".to_owned(),
                "Off".to_owned(),
            ),
        };

        let trusted = self
            .accessibility
            .trusted
            .or(self.status.accessibility_trusted)
            .unwrap_or(false);
        let accessibility_hover = if trusted {
            "Installed"
        } else {
            "Click to install"
        };
        let accessibility_button_title = if trusted { "Installed" } else { "Install" };
        let accessibility_help = if trusted {
            "Accessibility permission is installed for AI2AutoClick."
        } else {
            "Click to request Accessibility permission in System Settings."
        };

        let rate_text = format_clicks_per_sec(self.status.clicks_per_sec_tenths);
        let hover_rate_value = format!("{rate_text} (0.0–200.0)");
        let hover_hotkey_value = self
            .status
            .hotkey
            .as_ref()
            .map(HotkeySpec::display)
            .unwrap_or_else(|| "(none)".into());

        let (hotkey_value, hotkey_italic) = self.capture.button_value();

        text.insert("status".into(), status_text);
        text.insert("icon_asset".into(), icon_asset.into());
        text.insert("preview_asset".into(), preview_asset.into());
        text.insert(
            "toggle_help".into(),
            "Click to toggle clicking on or off".into(),
        );
        text.insert("accessibility".into(), "AI2AutoClick".into());
        text.insert("tooltip".into(), self.tooltip_text());
        text.insert("error".into(), self.error.clone());
        text.insert("version".into(), self.version.clone());

        // Dropdown controls
        text.insert("rate_label".into(), "Clicks per sec:".into());
        text.insert("rate_value".into(), rate_text);
        text.insert(
            "rate_tenths".into(),
            self.status.clicks_per_sec_tenths.to_string(),
        );
        text.insert("rate_tooltip".into(), RATE_TOOLTIP.into());
        text.insert("hotkey_prefix".into(), "On/off key/combo: ".into());
        text.insert("hotkey_value".into(), hotkey_value);
        text.insert(
            "accessibility_title".into(),
            accessibility_button_title.into(),
        );
        text.insert("accessibility_help".into(), accessibility_help.into());
        text.insert("info_label".into(), "AI2AutoClick website".into());
        text.insert("info_help".into(), format!("Open {WEBSITE_URL}"));
        text.insert("info_url".into(), WEBSITE_URL.into());
        text.insert("show_log".into(), "Log...".into());
        text.insert("quit".into(), "Quit".into());
        text.insert("open_menu".into(), "Open AI2AutoClick menu".into());

        // Hover panel 7 rows
        text.insert("hover_clicking_label".into(), "Clicking:".into());
        text.insert("hover_clicking_value".into(), hover_clicking_value);
        text.insert("hover_accessibility_label".into(), "Accessibility:".into());
        text.insert(
            "hover_accessibility_value".into(),
            accessibility_hover.into(),
        );
        text.insert("hover_hotkey_label".into(), "Hotkey:".into());
        text.insert("hover_hotkey_value".into(), hover_hotkey_value);
        text.insert("hover_rate_label".into(), "Clicks per sec:".into());
        text.insert("hover_rate_value".into(), hover_rate_value);
        text.insert("hover_log_label".into(), "Log:".into());
        if let Some(display) = &self.hover_log_value {
            text.insert("hover_log_value".into(), display.clone());
        }
        if let Some(path) = &self.hover_log_path {
            text.insert("hover_log_path".into(), path.clone());
        }
        text.insert("hover_version_label".into(), "Version:".into());
        text.insert("hover_site_label".into(), "Website:".into());

        flags.insert("is_on".into(), self.status.is_on == Some(true));
        flags.insert("accessibility_installed".into(), trusted);
        flags.insert("accessibility_actionable".into(), !trusted);
        flags.insert("hotkey_capturing".into(), self.capture.capturing);
        flags.insert("hotkey_italic".into(), hotkey_italic);
        flags.insert("quit_enabled".into(), !self.quitting);
        flags.insert("open_info".into(), self.open_info);
        flags.insert("terminate".into(), false);

        Projection { text, flags }
    }

    fn tooltip_text(&self) -> String {
        if !self.error.is_empty() {
            return self.error.clone();
        }
        match self.status.state {
            State::On => format!(
                "AI2AutoClick is On at {} clicks/sec. Click menu-bar icon to stop.",
                format_clicks_per_sec(self.status.clicks_per_sec_tenths)
            ),
            State::Off => "AI2AutoClick is Off. Use your hotkey to start clicking.".into(),
            State::Pending => "AI2AutoClick is updating.".into(),
            State::Error => "AI2AutoClick requires Accessibility permission.".into(),
        }
    }
}
// end projection.rs
