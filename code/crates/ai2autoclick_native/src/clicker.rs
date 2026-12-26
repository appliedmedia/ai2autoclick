// clicker.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Accessibility-gated synthetic left-click emission with self-surface exclusion and event tagging.

use crate::accessibility::AccessibilityApi;
pub use ai2autoclick_backend::contract::{
    Fault, SYNTHETIC_CLICK_USER_DATA, ScreenPoint, ScreenRect, UiSurfaces,
};
use std::sync::{Arc, Mutex};

/// Outcome of one scheduled click attempt after Accessibility and self-surface exclusion checks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ClickOutcome {
    /// A real OS synthetic left click was posted at the cursor location.
    Emitted,
    /// Skipped because the cursor was inside the open AI2AutoClick popup; carries cursor point for sparkle feedback.
    SkippedInPopup(ScreenPoint),
    /// Skipped because the cursor was over the AI2AutoClick menu-bar status item.
    SkippedInStatusItem,
}

/// Shared thread-safe bounds of AI2AutoClick's own UI surfaces excluded from synthetic clicks.
#[derive(Clone, Debug, Default)]
pub struct ClickExclusion {
    surfaces: Arc<Mutex<UiSurfaces>>,
}

impl ClickExclusion {
    /// Create an empty exclusion set until the native shell reports surface bounds.
    pub fn new() -> Self {
        Self::default()
    }

    /// Replace the active CoreGraphics bounds of the popup and menu-bar status item.
    pub fn update(&self, surfaces: UiSurfaces) {
        *self.surfaces.lock().expect("click exclusion lock poisoned") = surfaces;
    }

    /// Snapshot the currently excluded CoreGraphics UI surface bounds.
    pub fn snapshot(&self) -> UiSurfaces {
        *self.surfaces.lock().expect("click exclusion lock poisoned")
    }
}

/// Platform boundary for cursor inspection and synthetic primary mouse clicks.
pub trait ClickDevice: Send + Sync {
    /// Read the current cursor location in CoreGraphics global display coordinates.
    fn cursor_location(&self) -> Result<ScreenPoint, Fault> {
        Ok(ScreenPoint { x: 0.0, y: 0.0 })
    }

    /// Emit one left-mouse-down and left-mouse-up pair at an already-inspected CoreGraphics point.
    fn emit_left_click_at(&self, _point: ScreenPoint) -> Result<ClickOutcome, Fault> {
        self.emit_left_click()
    }

    /// Emit one left-mouse-down and left-mouse-up pair at the current cursor location.
    fn emit_left_click(&self) -> Result<ClickOutcome, Fault>;
}

/// Wrapper that strictly gates click emission on verified Accessibility trust and self-surface exclusion.
pub struct GatedClickDevice {
    accessibility: Arc<dyn AccessibilityApi>,
    inner: Arc<dyn ClickDevice>,
    exclusion: ClickExclusion,
}

impl GatedClickDevice {
    /// Construct a click device with an empty exclusion set that refuses clicks whenever Accessibility is untrusted.
    pub fn new(accessibility: Arc<dyn AccessibilityApi>, inner: Arc<dyn ClickDevice>) -> Self {
        Self::with_exclusion(accessibility, inner, ClickExclusion::new())
    }

    /// Construct a click device sharing `exclusion` bounds updated by `Ui::Surfaces::Bounds::Update`.
    pub fn with_exclusion(
        accessibility: Arc<dyn AccessibilityApi>,
        inner: Arc<dyn ClickDevice>,
        exclusion: ClickExclusion,
    ) -> Self {
        Self {
            accessibility,
            inner,
            exclusion,
        }
    }

    /// Access the shared exclusion handle for inspection or updates.
    pub fn exclusion(&self) -> &ClickExclusion {
        &self.exclusion
    }
}

impl ClickDevice for GatedClickDevice {
    fn cursor_location(&self) -> Result<ScreenPoint, Fault> {
        self.inner.cursor_location()
    }

    fn emit_left_click_at(&self, point: ScreenPoint) -> Result<ClickOutcome, Fault> {
        if !self.accessibility.is_trusted() {
            return Err(Fault::new(
                "accessibility_required",
                "Enable Accessibility for AI2AutoClick in System Settings.",
                true,
            ));
        }
        let surfaces = self.exclusion.snapshot();
        if surfaces.popup.is_some_and(|rect| rect.contains(point)) {
            return Ok(ClickOutcome::SkippedInPopup(point));
        }
        if surfaces
            .status_item
            .is_some_and(|rect| rect.contains(point))
        {
            return Ok(ClickOutcome::SkippedInStatusItem);
        }
        self.inner.emit_left_click_at(point)
    }

    fn emit_left_click(&self) -> Result<ClickOutcome, Fault> {
        if !self.accessibility.is_trusted() {
            return Err(Fault::new(
                "accessibility_required",
                "Enable Accessibility for AI2AutoClick in System Settings.",
                true,
            ));
        }
        // Read cursor ONCE so exclusion check and synthetic click target the exact same point.
        let cursor = self.inner.cursor_location()?;
        let surfaces = self.exclusion.snapshot();
        if surfaces.popup.is_some_and(|rect| rect.contains(cursor)) {
            return Ok(ClickOutcome::SkippedInPopup(cursor));
        }
        if surfaces
            .status_item
            .is_some_and(|rect| rect.contains(cursor))
        {
            return Ok(ClickOutcome::SkippedInStatusItem);
        }
        self.inner.emit_left_click_at(cursor)
    }
}

/// Production macOS synthetic left-click emitter using CoreGraphics `CGEventPost`.
#[cfg(target_os = "macos")]
pub struct SystemClickDevice;

#[cfg(target_os = "macos")]
mod macos {
    use super::{ClickOutcome, Fault, SYNTHETIC_CLICK_USER_DATA, ScreenPoint};
    use core_foundation::base::CFRelease;
    use std::{ffi::c_void, ptr};

    type CGEventRef = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    const K_CG_EVENT_LEFT_MOUSE_DOWN: u32 = 1;
    const K_CG_EVENT_LEFT_MOUSE_UP: u32 = 2;
    const K_CG_MOUSE_BUTTON_LEFT: u32 = 0;
    const K_CG_HID_EVENT_TAP: u32 = 0;
    const K_CG_EVENT_SOURCE_USER_DATA: u32 = 42;

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> u8;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventCreate(source: *const c_void) -> CGEventRef;
        fn CGEventGetLocation(event: CGEventRef) -> CGPoint;
        fn CGEventCreateMouseEvent(
            source: *const c_void,
            mouse_type: u32,
            mouse_cursor_position: CGPoint,
            mouse_button: u32,
        ) -> CGEventRef;
        fn CGEventSetIntegerValueField(event: CGEventRef, field: u32, value: i64);
        fn CGEventPost(tap: u32, event: CGEventRef);
    }

    /// Probe the current global cursor location in CoreGraphics top-left display coordinates.
    pub(super) fn cursor_location() -> Result<ScreenPoint, Fault> {
        let probe = unsafe { CGEventCreate(ptr::null()) };
        if probe.is_null() {
            return Err(Fault::new(
                "click_cursor_unavailable",
                "Could not read the current cursor location.",
                true,
            ));
        }
        let location = unsafe { CGEventGetLocation(probe) };
        unsafe { CFRelease(probe.cast()) };
        Ok(ScreenPoint {
            x: location.x,
            y: location.y,
        })
    }

    /// Emit a tagged synthetic left-down and left-up `CGEvent` pair at `point` if Accessibility is trusted.
    pub(super) fn post_left_click_at(point: ScreenPoint) -> Result<ClickOutcome, Fault> {
        if unsafe { AXIsProcessTrusted() == 0 } {
            return Err(Fault::new(
                "accessibility_required",
                "Enable Accessibility for AI2AutoClick in System Settings.",
                true,
            ));
        }
        let location = CGPoint {
            x: point.x,
            y: point.y,
        };
        let down = unsafe {
            CGEventCreateMouseEvent(
                ptr::null(),
                K_CG_EVENT_LEFT_MOUSE_DOWN,
                location,
                K_CG_MOUSE_BUTTON_LEFT,
            )
        };
        if down.is_null() {
            return Err(Fault::new(
                "click_event_failed",
                "Could not create synthetic mouse-down event.",
                true,
            ));
        }
        let up = unsafe {
            CGEventCreateMouseEvent(
                ptr::null(),
                K_CG_EVENT_LEFT_MOUSE_UP,
                location,
                K_CG_MOUSE_BUTTON_LEFT,
            )
        };
        if up.is_null() {
            unsafe { CFRelease(down.cast()) };
            return Err(Fault::new(
                "click_event_failed",
                "Could not create synthetic mouse-up event.",
                true,
            ));
        }

        unsafe {
            CGEventSetIntegerValueField(
                down,
                K_CG_EVENT_SOURCE_USER_DATA,
                SYNTHETIC_CLICK_USER_DATA,
            );
            CGEventSetIntegerValueField(up, K_CG_EVENT_SOURCE_USER_DATA, SYNTHETIC_CLICK_USER_DATA);
            CGEventPost(K_CG_HID_EVENT_TAP, down);
            CGEventPost(K_CG_HID_EVENT_TAP, up);
            CFRelease(down.cast());
            CFRelease(up.cast());
        }
        Ok(ClickOutcome::Emitted)
    }
}

#[cfg(target_os = "macos")]
impl ClickDevice for SystemClickDevice {
    fn cursor_location(&self) -> Result<ScreenPoint, Fault> {
        macos::cursor_location()
    }

    fn emit_left_click_at(&self, point: ScreenPoint) -> Result<ClickOutcome, Fault> {
        macos::post_left_click_at(point)
    }

    fn emit_left_click(&self) -> Result<ClickOutcome, Fault> {
        let cursor = macos::cursor_location()?;
        macos::post_left_click_at(cursor)
    }
}
// end clicker.rs
