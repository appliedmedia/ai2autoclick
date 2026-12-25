// hotkey.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Canonical global hotkey specification, modifier flags, and macOS display formatting.

use super::Fault;
use serde::{Deserialize, Serialize};

/// Modifier key state observed during live capture or persisted in a hotkey binding.
#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "mcp-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct ModifierFlags {
    /// Command key (`⌘`).
    pub cmd: bool,
    /// Control key (`⌃`).
    pub ctrl: bool,
    /// Shift key (`⇧`).
    pub shift: bool,
    /// Option / Alt key (`⌥`).
    pub opt: bool,
    /// Function / Globe key (`🌐`).
    pub fn_key: bool,
}

impl ModifierFlags {
    /// Return true when at least one modifier key is pressed.
    pub fn any(&self) -> bool {
        self.cmd || self.ctrl || self.shift || self.opt || self.fn_key
    }

    /// Format active modifiers in canonical macOS display order (`⌃⌥⇧⌘🌐`).
    pub fn format_glyphs(&self) -> String {
        let mut out = String::new();
        if self.ctrl {
            out.push('⌃');
        }
        if self.opt {
            out.push('⌥');
        }
        if self.shift {
            out.push('⇧');
        }
        if self.cmd {
            out.push('⌘');
        }
        if self.fn_key {
            out.push('🌐');
        }
        out
    }
}

/// Canonical global hotkey specification shared across Rust, native registration, and Swift UI.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[cfg_attr(feature = "mcp-schema", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct HotkeySpec {
    /// Command modifier (`⌘`).
    pub cmd: bool,
    /// Control modifier (`⌃`).
    pub ctrl: bool,
    /// Shift modifier (`⇧`).
    pub shift: bool,
    /// Option modifier (`⌥`).
    pub opt: bool,
    /// Function / Globe modifier (`🌐`).
    pub fn_key: bool,
    /// macOS virtual key code (Carbon `kVK_*` code, e.g. `8` for `C`).
    pub key_code: u16,
    /// Canonical key cap label (e.g. `"C"`, `"F6"`).
    pub key_label: String,
}

impl HotkeySpec {
    /// Default startup hotkey (`⌃⌥C`, macOS virtual key code `8`).
    pub fn default_hotkey() -> Self {
        Self {
            cmd: false,
            ctrl: true,
            shift: false,
            opt: true,
            fn_key: false,
            key_code: 8,
            key_label: "C".into(),
        }
    }

    /// Extract the modifier flags carried by this shortcut.
    pub fn modifiers(&self) -> ModifierFlags {
        ModifierFlags {
            cmd: self.cmd,
            ctrl: self.ctrl,
            shift: self.shift,
            opt: self.opt,
            fn_key: self.fn_key,
        }
    }

    /// Format the shortcut in canonical macOS glyph form (e.g. `⌃⌥C` or bare `F6`).
    pub fn display(&self) -> String {
        let mut out = self.modifiers().format_glyphs();
        out.push_str(self.key_label.trim());
        out
    }

    /// Validate that the key label is non-empty, printable, and single-line.
    pub fn validate(&self) -> Result<(), Fault> {
        let label = self.key_label.trim();
        if label.is_empty() || label.len() > 32 || label.chars().any(|ch| ch.is_control()) {
            return Err(Fault::new(
                "invalid_hotkey",
                "Hotkey label must be non-empty single-line text.",
                true,
            ));
        }
        Ok(())
    }
}

/// Request to configure or clear the active global hotkey.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HotkeyUpdate {
    /// Replacement shortcut, or `None` to clear and unregister the global hotkey.
    pub hotkey: Option<HotkeySpec>,
}

/// Observed result of registering or clearing the active global hotkey.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HotkeyConfigured {
    /// Active shortcut after native registration, or `None` when cleared.
    pub hotkey: Option<HotkeySpec>,
    /// True when the requested native registration succeeded.
    pub registered: bool,
}

/// Terminal outcome for an interactive hotkey capture session (`Hotkey::Capture::Shortcut::End`).
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "outcome", rename_all = "snake_case", deny_unknown_fields)]
pub enum HotkeyCaptureOutcome {
    /// User pressed a regular key or key combination to bind.
    Committed {
        /// Captured shortcut specification.
        hotkey: HotkeySpec,
    },
    /// User clicked away, lost focus, or pressed Escape to clear the shortcut.
    Cleared,
}

/// Rust-owned state for the interactive hotkey capture control.
#[derive(Clone, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct HotkeyCapturePresentation {
    /// True while the user is actively capturing a replacement shortcut.
    pub capturing: bool,
    /// Modifiers currently held down while capturing.
    pub held_modifiers: ModifierFlags,
    /// Active committed hotkey, or `None` when cleared.
    pub active_hotkey: Option<HotkeySpec>,
}

impl HotkeyCapturePresentation {
    /// Return the visible suffix text and whether it should render in italic placeholder style.
    pub fn button_value(&self) -> (String, bool) {
        if self.capturing {
            if self.held_modifiers.any() {
                (format!("{}…", self.held_modifiers.format_glyphs()), false)
            } else {
                ("(press a key/combo to use)".into(), true)
            }
        } else if let Some(hotkey) = &self.active_hotkey {
            (hotkey.display(), false)
        } else {
            ("(none)".into(), true)
        }
    }
}
// end hotkey.rs
