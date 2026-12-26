// accessibility.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Non-prompting Accessibility trust queries and explicit user-initiated prompt requests.

/// Deep link opening macOS System Settings -> Privacy & Security -> Accessibility.
pub const ACCESSIBILITY_SETTINGS_URL: &str =
    "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility";

/// Platform boundary for macOS Accessibility trust checks.
pub trait AccessibilityApi: Send + Sync {
    /// Non-prompting trust check safe for menu open, hover, and click gating.
    fn is_trusted(&self) -> bool;
    /// Explicit prompting check invoked ONLY when the user clicks Install.
    fn request_prompt(&self) -> bool;
}

/// Real macOS Accessibility API wrapper using ApplicationServices.
#[cfg(target_os = "macos")]
pub struct SystemAccessibility;

#[cfg(target_os = "macos")]
mod macos {
    use super::ACCESSIBILITY_SETTINGS_URL;
    use core_foundation::{
        base::TCFType,
        boolean::CFBoolean,
        dictionary::{CFDictionary, CFDictionaryRef},
        string::{CFString, CFStringRef},
    };
    use std::process::{Command, Stdio};

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        fn AXIsProcessTrusted() -> u8;
        fn AXIsProcessTrustedWithOptions(options: CFDictionaryRef) -> u8;
        static kAXTrustedCheckOptionPrompt: CFStringRef;
    }

    pub(super) fn trusted() -> bool {
        unsafe { AXIsProcessTrusted() != 0 }
    }

    pub(super) fn prompt() -> bool {
        let key = unsafe { CFString::wrap_under_get_rule(kAXTrustedCheckOptionPrompt) };
        let options = CFDictionary::from_CFType_pairs(&[(key, CFBoolean::true_value())]);
        let already_trusted =
            unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) != 0 };
        if !already_trusted {
            let _ = Command::new("/usr/bin/open")
                .arg(ACCESSIBILITY_SETTINGS_URL)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
        already_trusted
    }
}

#[cfg(target_os = "macos")]
impl AccessibilityApi for SystemAccessibility {
    fn is_trusted(&self) -> bool {
        macos::trusted()
    }

    fn request_prompt(&self) -> bool {
        macos::prompt()
    }
}
// end accessibility.rs
