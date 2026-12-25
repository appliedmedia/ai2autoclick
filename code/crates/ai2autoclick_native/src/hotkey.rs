// hotkey.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Global hotkey registration via Carbon `RegisterEventHotKey` and `CGEventTap` for `fn_key`.

use ai2autoclick_backend::contract::{Fault, HotkeySpec};
use std::sync::Arc;

/// Callback invoked on native hotkey press.
pub type HotkeyCallback = Arc<dyn Fn() + Send + Sync>;

/// Platform boundary for registering, replacing, or clearing the global on/off hotkey.
pub trait HotkeyRegistrar: Send + Sync {
    /// Register `spec` or clear the current registration when `spec` is `None`.
    fn register(&self, spec: Option<HotkeySpec>, on_trigger: HotkeyCallback) -> Result<(), Fault>;
    /// Unregister any active global hotkey immediately.
    fn unregister(&self);
}

/// Real macOS global hotkey registrar supporting Carbon shortcuts and `fn_key` event taps.
#[cfg(target_os = "macos")]
pub struct SystemHotkeyRegistrar {
    inner: std::sync::Mutex<macos::ActiveHotkey>,
}

#[cfg(target_os = "macos")]
impl Default for SystemHotkeyRegistrar {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(target_os = "macos")]
impl SystemHotkeyRegistrar {
    /// Create a registrar with no active shortcut until configured by the owner.
    pub fn new() -> Self {
        Self {
            inner: std::sync::Mutex::new(macos::ActiveHotkey::None),
        }
    }
}

#[cfg(target_os = "macos")]
impl Drop for SystemHotkeyRegistrar {
    fn drop(&mut self) {
        self.unregister();
    }
}

#[cfg(target_os = "macos")]
impl HotkeyRegistrar for SystemHotkeyRegistrar {
    fn register(&self, spec: Option<HotkeySpec>, on_trigger: HotkeyCallback) -> Result<(), Fault> {
        let mut active = self.inner.lock().expect("hotkey registrar poisoned");
        active.clear();
        let Some(spec) = spec else {
            return Ok(());
        };
        spec.validate()?;
        if spec.fn_key {
            *active = macos::register_fn_tap(spec, on_trigger)?;
        } else {
            *active = macos::register_carbon(spec, on_trigger)?;
        }
        Ok(())
    }

    fn unregister(&self) {
        if let Ok(mut active) = self.inner.lock() {
            active.clear();
        }
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::HotkeyCallback;
    use ai2autoclick_backend::contract::{Fault, HotkeySpec};
    use core_foundation::{
        base::CFRelease,
        runloop::{
            CFRunLoopAddSource, CFRunLoopGetCurrent, CFRunLoopRef, CFRunLoopRemoveSource,
            CFRunLoopRun, CFRunLoopSourceRef, CFRunLoopStop, kCFRunLoopCommonModes,
        },
    };
    use std::{
        ffi::c_void,
        ptr,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc,
        },
        thread::{self, JoinHandle},
    };

    const K_EVENT_CLASS_KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
    const K_EVENT_HOT_KEY_PRESSED: u32 = 5;
    const SIGNATURE_AIAC: u32 = u32::from_be_bytes(*b"AIAC");
    const HOTKEY_ID: u32 = 1;

    const CMD_KEY: u32 = 1 << 8;
    const SHIFT_KEY: u32 = 1 << 9;
    const OPTION_KEY: u32 = 1 << 11;
    const CONTROL_KEY: u32 = 1 << 12;

    const K_CG_SESSION_EVENT_TAP: u32 = 1;
    const K_CG_HEAD_INSERT_EVENT_TAP: u32 = 0;
    const K_CG_EVENT_TAP_OPTION_LISTEN_ONLY: u32 = 1;
    const K_CG_EVENT_KEY_DOWN: u32 = 10;
    const K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
    const K_CG_KEYBOARD_EVENT_KEYCODE: u32 = 9;
    const K_CG_KEYBOARD_EVENT_AUTOREPEAT: u32 = 8;

    const FLAG_SHIFT: u64 = 0x0002_0000;
    const FLAG_CTRL: u64 = 0x0004_0000;
    const FLAG_OPT: u64 = 0x0008_0000;
    const FLAG_CMD: u64 = 0x0010_0000;
    const FLAG_FN: u64 = 0x0080_0000;

    #[repr(C)]
    struct EventTypeSpec {
        event_class: u32,
        event_kind: u32,
    }

    #[repr(C)]
    struct EventHotKeyID {
        signature: u32,
        id: u32,
    }

    type EventTargetRef = *mut c_void;
    type EventHandlerCallRef = *mut c_void;
    type EventRef = *mut c_void;
    type EventHandlerRef = *mut c_void;
    type EventHotKeyRef = *mut c_void;
    type CFMachPortRef = *mut c_void;
    type CGEventRef = *mut c_void;

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn GetApplicationEventTarget() -> EventTargetRef;
        fn InstallEventHandler(
            in_target: EventTargetRef,
            in_handler: unsafe extern "C" fn(EventHandlerCallRef, EventRef, *mut c_void) -> i32,
            in_num_types: u32,
            in_list: *const EventTypeSpec,
            in_user_data: *mut c_void,
            out_ref: *mut EventHandlerRef,
        ) -> i32;
        fn RemoveEventHandler(in_handler_ref: EventHandlerRef) -> i32;
        fn RegisterEventHotKey(
            in_hot_key_code: u32,
            in_hot_key_modifiers: u32,
            in_hot_key_id: EventHotKeyID,
            in_target: EventTargetRef,
            in_options: u32,
            out_ref: *mut EventHotKeyRef,
        ) -> i32;
        fn UnregisterEventHotKey(in_hot_key: EventHotKeyRef) -> i32;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventTapCreate(
            tap: u32,
            place: u32,
            options: u32,
            events_of_interest: u64,
            callback: unsafe extern "C" fn(*mut c_void, u32, CGEventRef, *mut c_void) -> CGEventRef,
            user_info: *mut c_void,
        ) -> CFMachPortRef;
        fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
        fn CGEventGetFlags(event: CGEventRef) -> u64;
        fn CGEventGetIntegerValueField(event: CGEventRef, field: u32) -> i64;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFMachPortCreateRunLoopSource(
            allocator: *const c_void,
            port: CFMachPortRef,
            order: isize,
        ) -> CFRunLoopSourceRef;
        fn CFMachPortInvalidate(port: CFMachPortRef);
    }

    struct CarbonContext {
        callback: HotkeyCallback,
    }

    unsafe extern "C" fn carbon_handler(
        _call: EventHandlerCallRef,
        _event: EventRef,
        user_data: *mut c_void,
    ) -> i32 {
        if !user_data.is_null() {
            let ctx = unsafe { &*(user_data as *const CarbonContext) };
            (ctx.callback)();
        }
        0
    }

    pub(super) struct CarbonRegistration {
        hotkey_ref: EventHotKeyRef,
        handler_ref: EventHandlerRef,
        context: *mut CarbonContext,
    }

    unsafe impl Send for CarbonRegistration {}

    impl CarbonRegistration {
        fn unregister(self) {
            unsafe {
                if !self.hotkey_ref.is_null() {
                    let _ = UnregisterEventHotKey(self.hotkey_ref);
                }
                if !self.handler_ref.is_null() {
                    let _ = RemoveEventHandler(self.handler_ref);
                }
                if !self.context.is_null() {
                    drop(Box::from_raw(self.context));
                }
            }
        }
    }

    struct TapContext {
        spec: HotkeySpec,
        callback: HotkeyCallback,
        port: CFMachPortRef,
    }

    unsafe extern "C" fn fn_tap_callback(
        _proxy: *mut c_void,
        event_type: u32,
        event: CGEventRef,
        user_data: *mut c_void,
    ) -> CGEventRef {
        if user_data.is_null() {
            return event;
        }
        let ctx = unsafe { &*(user_data as *const TapContext) };
        if event_type == K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT {
            unsafe { CGEventTapEnable(ctx.port, true) };
            return event;
        }
        if event_type == K_CG_EVENT_KEY_DOWN {
            let autorepeat =
                unsafe { CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_AUTOREPEAT) };
            if autorepeat != 0 {
                return event;
            }
            let code = unsafe { CGEventGetIntegerValueField(event, K_CG_KEYBOARD_EVENT_KEYCODE) };
            let flags = unsafe { CGEventGetFlags(event) };
            if code == i64::from(ctx.spec.key_code)
                && ((flags & FLAG_CMD) != 0) == ctx.spec.cmd
                && ((flags & FLAG_CTRL) != 0) == ctx.spec.ctrl
                && ((flags & FLAG_SHIFT) != 0) == ctx.spec.shift
                && ((flags & FLAG_OPT) != 0) == ctx.spec.opt
                && ((flags & FLAG_FN) != 0) == ctx.spec.fn_key
            {
                (ctx.callback)();
            }
        }
        event
    }

    struct SendRunLoop(CFRunLoopRef);
    unsafe impl Send for SendRunLoop {}

    pub(super) struct FnTapRegistration {
        stopping: Arc<AtomicBool>,
        runloop: SendRunLoop,
        handle: Option<JoinHandle<()>>,
    }

    impl FnTapRegistration {
        fn unregister(mut self) {
            self.stopping.store(true, Ordering::Release);
            if !self.runloop.0.is_null() {
                unsafe { CFRunLoopStop(self.runloop.0) };
            }
            if let Some(handle) = self.handle.take() {
                let _ = handle.join();
            }
        }
    }

    pub(super) enum ActiveHotkey {
        None,
        Carbon(CarbonRegistration),
        FnTap(FnTapRegistration),
    }

    impl ActiveHotkey {
        pub(super) fn clear(&mut self) {
            match std::mem::replace(self, Self::None) {
                Self::None => {}
                Self::Carbon(reg) => reg.unregister(),
                Self::FnTap(reg) => reg.unregister(),
            }
        }
    }

    pub(super) fn register_carbon(
        spec: HotkeySpec,
        callback: HotkeyCallback,
    ) -> Result<ActiveHotkey, Fault> {
        let mut modifiers = 0_u32;
        if spec.cmd {
            modifiers |= CMD_KEY;
        }
        if spec.shift {
            modifiers |= SHIFT_KEY;
        }
        if spec.opt {
            modifiers |= OPTION_KEY;
        }
        if spec.ctrl {
            modifiers |= CONTROL_KEY;
        }
        let target = unsafe { GetApplicationEventTarget() };
        if target.is_null() {
            return Err(Fault::new(
                "hotkey_target_unavailable",
                "Application event target is unavailable for hotkey registration.",
                true,
            ));
        }
        let context = Box::into_raw(Box::new(CarbonContext { callback }));
        let event_type = EventTypeSpec {
            event_class: K_EVENT_CLASS_KEYBOARD,
            event_kind: K_EVENT_HOT_KEY_PRESSED,
        };
        let mut handler_ref: EventHandlerRef = ptr::null_mut();
        let status = unsafe {
            InstallEventHandler(
                target,
                carbon_handler,
                1,
                &event_type,
                context.cast(),
                &mut handler_ref,
            )
        };
        if status != 0 || handler_ref.is_null() {
            unsafe { drop(Box::from_raw(context)) };
            return Err(Fault::new(
                "hotkey_handler_failed",
                "Could not install macOS hotkey handler.",
                true,
            ));
        }
        let hotkey_id = EventHotKeyID {
            signature: SIGNATURE_AIAC,
            id: HOTKEY_ID,
        };
        let mut hotkey_ref: EventHotKeyRef = ptr::null_mut();
        let status = unsafe {
            RegisterEventHotKey(
                u32::from(spec.key_code),
                modifiers,
                hotkey_id,
                target,
                0,
                &mut hotkey_ref,
            )
        };
        if status != 0 || hotkey_ref.is_null() {
            unsafe {
                let _ = RemoveEventHandler(handler_ref);
                drop(Box::from_raw(context));
            }
            return Err(Fault::new(
                "hotkey_register_failed",
                "Could not register global hotkey with macOS.",
                true,
            ));
        }
        Ok(ActiveHotkey::Carbon(CarbonRegistration {
            hotkey_ref,
            handler_ref,
            context,
        }))
    }

    pub(super) fn register_fn_tap(
        spec: HotkeySpec,
        callback: HotkeyCallback,
    ) -> Result<ActiveHotkey, Fault> {
        let stopping = Arc::new(AtomicBool::new(false));
        let thread_stopping = stopping.clone();
        let (ready_tx, ready_rx) = mpsc::channel::<Result<SendRunLoop, Fault>>();
        let handle = thread::Builder::new()
            .name("autoclick-fn-hotkey".into())
            .spawn(move || {
                let context = Box::into_raw(Box::new(TapContext {
                    spec,
                    callback,
                    port: ptr::null_mut(),
                }));
                let mask = 1_u64 << K_CG_EVENT_KEY_DOWN;
                let port = unsafe {
                    CGEventTapCreate(
                        K_CG_SESSION_EVENT_TAP,
                        K_CG_HEAD_INSERT_EVENT_TAP,
                        K_CG_EVENT_TAP_OPTION_LISTEN_ONLY,
                        mask,
                        fn_tap_callback,
                        context.cast(),
                    )
                };
                if port.is_null() {
                    unsafe { drop(Box::from_raw(context)) };
                    let _ = ready_tx.send(Err(Fault::new(
                        "hotkey_fn_tap_unavailable",
                        "Enable Accessibility in System Settings to use fn-key hotkeys.",
                        true,
                    )));
                    return;
                }
                unsafe { (*context).port = port };
                let source = unsafe { CFMachPortCreateRunLoopSource(ptr::null(), port, 0) };
                if source.is_null() {
                    unsafe {
                        CFMachPortInvalidate(port);
                        CFRelease(port.cast());
                        drop(Box::from_raw(context));
                    }
                    let _ = ready_tx.send(Err(Fault::new(
                        "hotkey_fn_tap_unavailable",
                        "Could not attach fn-key hotkey runloop source.",
                        true,
                    )));
                    return;
                }
                let runloop = unsafe { CFRunLoopGetCurrent() };
                unsafe {
                    CFRunLoopAddSource(runloop, source, kCFRunLoopCommonModes);
                    CGEventTapEnable(port, true);
                }
                let _ = ready_tx.send(Ok(SendRunLoop(runloop)));
                if !thread_stopping.load(Ordering::Acquire) {
                    unsafe { CFRunLoopRun() };
                }
                unsafe {
                    CGEventTapEnable(port, false);
                    CFRunLoopRemoveSource(runloop, source, kCFRunLoopCommonModes);
                    CFMachPortInvalidate(port);
                    CFRelease(source.cast());
                    CFRelease(port.cast());
                    drop(Box::from_raw(context));
                }
            })
            .map_err(|_| {
                Fault::new(
                    "hotkey_thread_failed",
                    "Could not start fn-key hotkey monitor thread.",
                    true,
                )
            })?;
        match ready_rx.recv() {
            Ok(Ok(runloop)) => Ok(ActiveHotkey::FnTap(FnTapRegistration {
                stopping,
                runloop,
                handle: Some(handle),
            })),
            Ok(Err(fault)) => {
                let _ = handle.join();
                Err(fault)
            }
            Err(_) => {
                let _ = handle.join();
                Err(Fault::new(
                    "hotkey_fn_tap_unavailable",
                    "fn-key hotkey monitor exited unexpectedly.",
                    true,
                ))
            }
        }
    }
}
// end hotkey.rs
