// accessibility.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Non-prompting Accessibility trust queries and explicit user-initiated prompt requests.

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
    use core_foundation::{
        base::TCFType,
        boolean::CFBoolean,
        dictionary::{CFDictionary, CFDictionaryRef},
        string::{CFString, CFStringRef},
    };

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
        unsafe { AXIsProcessTrustedWithOptions(options.as_concrete_TypeRef()) != 0 }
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
