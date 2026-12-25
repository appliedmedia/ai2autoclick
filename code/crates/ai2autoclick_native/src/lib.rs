// lib.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Native macOS OS-only seam for Accessibility, synthetic clicks, hotkeys, and identity.

pub mod accessibility;
pub mod clicker;
pub mod hotkey;
#[cfg(target_os = "macos")]
pub mod identity;
#[cfg(target_os = "macos")]
pub mod launch;
// end lib.rs
