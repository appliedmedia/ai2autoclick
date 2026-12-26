// accessibility.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Non-prompting Accessibility trust queries and explicit user-initiated prompt requests.

use ai2autoclick_backend::contract::Fault;

/// Deep link opening macOS System Settings -> Privacy & Security -> Accessibility.
pub const ACCESSIBILITY_SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

/// Platform boundary for macOS Accessibility trust checks.
pub trait AccessibilityApi: Send + Sync {
    /// Non-prompting trust check safe for menu open, hover, and click gating.
    fn is_trusted(&self) -> bool;
    /// Explicit prompting check invoked ONLY when the user clicks Install.
    fn request_prompt(&self) -> Result<bool, Fault>;
}

/// Real macOS Accessibility API wrapper using ApplicationServices and LaunchServices.
#[cfg(target_os = "macos")]
pub struct SystemAccessibility;

#[cfg(target_os = "macos")]
mod macos {
    use super::ACCESSIBILITY_SETTINGS_URL;
    use ai2autoclick_backend::contract::Fault;
    use core_foundation::{
        base::{CFRelease, TCFType},
        boolean::CFBoolean,
        dictionary::{CFDictionary, CFDictionaryRef},
        string::{CFString, CFStringRef},
    };
    use std::{ffi::c_void, ptr};

    type CFURLRef = *const c_void;

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> u8;
        fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> u8;
        static kAXTrustedCheckOptionPrompt: CFStringRef;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFURLCreateWithString(
            allocator: *const c_void,
            url_string: CFStringRef,
            base_url: CFURLRef,
        ) -> CFURLRef;
    }

    #[link(name = "CoreServices", kind = "framework")]
    unsafe extern "C" {
        fn LSOpenCFURLRef(in_url: CFURLRef, out_launched_url: *mut CFURLRef) -> i32;
    }

    pub(super) fn trusted() -> bool {
        unsafe { AXIsProcessTrusted() != 0 }
    }

    /// Prompt via `AXIsProcessTrustedWithOptions` and, if still untrusted, open System Settings non-blockingly via LaunchServices.
    pub(super) fn prompt() -> Result<bool, Fault> {
        let key = unsafe { CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt) };
        let options = CFDictionary::from_CFType_pairs(&[(key, CFBoolean::true_value())]);
        let already_trusted =
            unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) != 0 };
        if !already_trusted {
            let cf_url_str = CFString::new(ACCESSIBILITY_SETTINGS_URL);
            let url = unsafe {
                CFURLCreateWithString(ptr::null(), cf_url_str.as_concrete_TypeRef(), ptr::null())
            };
            if url.is_null() {
                return Err(Fault::new(
                    "accessibility_settings_open_failed",
                    "Could not build the System Settings Accessibility URL.",
                    true,
                ));
            }
            let status = unsafe { LSOpenCFURLRef(url, ptr::null_mut()) };
            unsafe { CFRelease(url) };
            if status != 0 {
                return Err(Fault::new(
                    "accessibility_settings_open_failed",
                    &format!(
                        "Could not open System Settings Accessibility pane (OSStatus {status})."
                    ),
                    true,
                ));
            }
        }
        Ok(already_trusted)
    }
}

#[cfg(target_os = "macos")]
impl AccessibilityApi for SystemAccessibility {
    fn is_trusted(&self) -> bool {
        macos::trusted()
    }

    fn request_prompt(&self) -> Result<bool, Fault> {
        macos::prompt()
    }
}
// end accessibility.rs
