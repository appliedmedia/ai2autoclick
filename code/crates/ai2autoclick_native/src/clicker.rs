// clicker.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Accessibility-gated synthetic left-click emission at the current cursor position.

use crate::accessibility::AccessibilityApi;
use ai2autoclick_backend::contract::Fault;
use std::sync::Arc;

/// Platform boundary for emitting a single synthetic primary mouse click.
pub trait ClickDevice: Send + Sync {
    /// Emit one left-mouse-down and left-mouse-up pair at the current cursor location.
    fn emit_left_click(&self) -> Result<(), Fault>;
}

/// Wrapper that strictly gates click emission on verified non-prompting Accessibility trust.
pub struct GatedClickDevice {
    accessibility: Arc<dyn AccessibilityApi>,
    inner: Arc<dyn ClickDevice>,
}

impl GatedClickDevice {
    /// Construct a click device that refuses synthetic events whenever Accessibility is untrusted.
    pub fn new(accessibility: Arc<dyn AccessibilityApi>, inner: Arc<dyn ClickDevice>) -> Self {
        Self {
            accessibility,
            inner,
        }
    }
}

impl ClickDevice for GatedClickDevice {
    fn emit_left_click(&self) -> Result<(), Fault> {
        if !self.accessibility.is_trusted() {
            return Err(Fault::new(
                "accessibility_required",
                "Enable Accessibility for AI2AutoClick in System Settings.",
                true,
            ));
        }
        self.inner.emit_left_click()
    }
}

/// Production macOS synthetic left-click emitter using CoreGraphics `CGEventPost`.
#[cfg(target_os = "macos")]
pub struct SystemClickDevice;

#[cfg(target_os = "macos")]
mod macos {
    use ai2autoclick_backend::contract::Fault;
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
        fn CGEventPost(tap: u32, event: CGEventRef);
    }

    pub(super) fn post_left_click() -> Result<(), Fault> {
        if unsafe { AXIsProcessTrusted() == 0 } {
            return Err(Fault::new(
                "accessibility_required",
                "Enable Accessibility for AI2AutoClick in System Settings.",
                true,
            ));
        }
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
            CGEventPost(K_CG_HID_EVENT_TAP, down);
            CGEventPost(K_CG_HID_EVENT_TAP, up);
            CFRelease(down.cast());
            CFRelease(up.cast());
        }
        Ok(())
    }
}

#[cfg(target_os = "macos")]
impl ClickDevice for SystemClickDevice {
    fn emit_left_click(&self) -> Result<(), Fault> {
        macos::post_left_click()
    }
}
// end clicker.rs
