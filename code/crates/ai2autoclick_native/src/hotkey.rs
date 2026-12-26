// hotkey.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Global hotkey registration via main-thread Carbon `RegisterEventHotKey` and `CGEventTap` for `fn_key`.

use ai2autoclick_backend::contract::{Fault, HotkeySpec};
use std::sync::Arc;

/// Callback invoked on native hotkey press.
pub type HotkeyCallback = Arc<dyn Fn() + Send + Sync>;

/// Platform boundary for registering, replacing, inspecting, or clearing the global on/off hotkey.
pub trait HotkeyRegistrar: Send + Sync {
    /// Register `spec` or clear the current registration when `spec` is `None`.
    fn register(&self, spec: Option<HotkeySpec>, on_trigger: HotkeyCallback) -> Result<(), Fault>;
    /// Unregister any active global hotkey immediately.
    fn unregister(&self);
    /// Return the shortcut actually registered with the OS right now, or `None` when unregistered.
    fn active_hotkey(&self) -> Option<HotkeySpec>;
}

/// Real macOS global hotkey registrar serializing Carbon FFI onto the main thread and retaining tap runloops.
#[cfg(target_os = "macos")]
pub struct SystemHotkeyRegistrar {
    inner: std::sync::Mutex<macos::RegistrarState>,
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
            inner: std::sync::Mutex::new(macos::RegistrarState::default()),
        }
    }
}

#[cfg(target_os = "macos")]
impl Drop for SystemHotkeyRegistrar {
    fn drop(&mut self) {
        let taken = {
            let Ok(mut state) = self.inner.lock() else {
                return;
            };
            state.closed = true;
            state.generation = state.generation.wrapping_add(1);
            state.take_active()
        };
        taken.clear();
    }
}

#[cfg(target_os = "macos")]
impl HotkeyRegistrar for SystemHotkeyRegistrar {
    fn register(&self, spec: Option<HotkeySpec>, on_trigger: HotkeyCallback) -> Result<(), Fault> {
        if let Some(ref candidate) = spec {
            candidate.validate()?;
        }
        // Snapshot and detach prior registration under lock, then drop lock BEFORE main-thread FFI (ARCH-3/QUAL-2).
        let (my_gen, old_active, previous) = {
            let mut state = self.inner.lock().expect("hotkey registrar poisoned");
            if state.closed {
                return Err(Fault::new(
                    "hotkey_registrar_closed",
                    "Hotkey registrar is shutting down.",
                    false,
                ));
            }
            state.generation = state.generation.wrapping_add(1);
            let my_gen = state.generation;
            let (old_active, previous) = state.detach_for_update();
            (my_gen, old_active, previous)
        };
        old_active.clear();

        let Some(spec) = spec else {
            return Ok(());
        };
        let registered = if spec.fn_key {
            macos::register_fn_tap(spec.clone(), on_trigger.clone())
        } else {
            macos::register_carbon(spec.clone(), on_trigger.clone())
        };
        match registered {
            Ok(active) => {
                let stale = {
                    let mut state = self.inner.lock().expect("hotkey registrar poisoned");
                    if state.closed || state.generation != my_gen {
                        Some((state.closed, active))
                    } else {
                        state.active = active;
                        state.spec = Some(spec);
                        state.callback = Some(on_trigger);
                        None
                    }
                };
                if let Some((closed, stale_active)) = stale {
                    // Release lock BEFORE clearing superseded OS registration.
                    stale_active.clear();
                    if closed {
                        return Err(Fault::new(
                            "hotkey_registrar_closed",
                            "Hotkey registrar is shutting down.",
                            false,
                        ));
                    }
                }
                Ok(())
            }
            Err(fault) => {
                // Attempt to restore previous OS registration WITHOUT holding self.inner across FFI.
                let should_restore = {
                    let state = self.inner.lock().expect("hotkey registrar poisoned");
                    !state.closed && state.generation == my_gen
                };
                if should_restore && let Some((prev_spec, prev_cb)) = previous {
                    let restored = if prev_spec.fn_key {
                        macos::register_fn_tap(prev_spec.clone(), prev_cb.clone())
                    } else {
                        macos::register_carbon(prev_spec.clone(), prev_cb.clone())
                    };
                    if let Ok(active) = restored {
                        let stale = {
                            let mut state = self.inner.lock().expect("hotkey registrar poisoned");
                            if state.closed || state.generation != my_gen {
                                Some(active)
                            } else {
                                state.active = active;
                                state.spec = Some(prev_spec);
                                state.callback = Some(prev_cb);
                                None
                            }
                        };
                        if let Some(stale_active) = stale {
                            stale_active.clear();
                        }
                    }
                }
                Err(fault)
            }
        }
    }

    fn unregister(&self) {
        let taken = {
            let Ok(mut state) = self.inner.lock() else {
                return;
            };
            state.generation = state.generation.wrapping_add(1);
            state.take_active()
        };
        taken.clear();
    }

    fn active_hotkey(&self) -> Option<HotkeySpec> {
        self.inner.lock().ok().and_then(|state| state.spec.clone())
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use super::HotkeyCallback;
    use ai2autoclick_backend::contract::{Fault, HotkeySpec};
    use core_foundation::{
        base::{CFRelease, CFRetain},
        runloop::{
            CFRunLoopAddSource, CFRunLoopGetCurrent, CFRunLoopRef, CFRunLoopRemoveSource,
            CFRunLoopRunInMode, CFRunLoopSourceRef, CFRunLoopStop, kCFRunLoopCommonModes,
            kCFRunLoopDefaultMode,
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
    const K_EVENT_PARAM_DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");
    const TYPE_EVENT_HOT_KEY_ID: u32 = u32::from_be_bytes(*b"hkid");
    const EVENT_NOT_HANDLED_ERR: i32 = -9874;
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
    const K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFF;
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

    unsafe extern "C" {
        fn pthread_main_np() -> libc::c_int;
        static _dispatch_main_q: c_void;
        fn dispatch_sync_f(
            queue: *mut c_void,
            context: *mut c_void,
            work: unsafe extern "C" fn(*mut c_void),
        );
    }

    /// Execute `work` synchronously on the macOS main thread to serialize all Carbon Event Manager FFI.
    fn run_on_main_thread<F, R>(work: F) -> R
    where
        F: FnOnce() -> R + Send,
        R: Send,
    {
        if unsafe { pthread_main_np() } != 0 {
            return work();
        }
        struct Payload<F, R> {
            work: Option<F>,
            output: Option<R>,
        }
        unsafe extern "C" fn trampoline<F, R>(ctx: *mut c_void)
        where
            F: FnOnce() -> R + Send,
            R: Send,
        {
            let payload = unsafe { &mut *(ctx as *mut Payload<F, R>) };
            if let Some(work) = payload.work.take() {
                payload.output = Some(work());
            }
        }
        let mut payload = Payload {
            work: Some(work),
            output: None,
        };
        unsafe {
            dispatch_sync_f(
                (&raw const _dispatch_main_q).cast_mut(),
                (&raw mut payload).cast(),
                trampoline::<F, R>,
            );
        }
        payload
            .output
            .expect("main-queue dispatch must produce result")
    }

    #[link(name = "Carbon", kind = "framework")]
    unsafe extern "C" {
        fn GetEventDispatcherTarget() -> EventTargetRef;
        fn GetEventParameter(
            in_event: EventRef,
            in_name: u32,
            in_desired_type: u32,
            out_actual_type: *mut u32,
            in_buffer_size: usize,
            out_actual_size: *mut usize,
            out_data: *mut c_void,
        ) -> i32;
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
        event: EventRef,
        user_data: *mut c_void,
    ) -> i32 {
        if user_data.is_null() {
            return EVENT_NOT_HANDLED_ERR;
        }
        let mut hotkey_id = EventHotKeyID {
            signature: 0,
            id: 0,
        };
        let status = unsafe {
            GetEventParameter(
                event,
                K_EVENT_PARAM_DIRECT_OBJECT,
                TYPE_EVENT_HOT_KEY_ID,
                ptr::null_mut(),
                std::mem::size_of::<EventHotKeyID>(),
                ptr::null_mut(),
                (&raw mut hotkey_id).cast(),
            )
        };
        if status != 0 || hotkey_id.signature != SIGNATURE_AIAC || hotkey_id.id != HOTKEY_ID {
            return EVENT_NOT_HANDLED_ERR;
        }
        let ctx = unsafe { &*(user_data as *const CarbonContext) };
        (ctx.callback)();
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
            let reg = self;
            run_on_main_thread(move || unsafe {
                let reg = reg;
                if !reg.hotkey_ref.is_null() {
                    let _ = UnregisterEventHotKey(reg.hotkey_ref);
                }
                if !reg.handler_ref.is_null() {
                    let _ = RemoveEventHandler(reg.handler_ref);
                }
                if !reg.context.is_null() {
                    drop(Box::from_raw(reg.context));
                }
            });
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
        if event_type == K_CG_EVENT_TAP_DISABLED_BY_TIMEOUT
            || event_type == K_CG_EVENT_TAP_DISABLED_BY_USER_INPUT
        {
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
            if !self.runloop.0.is_null() {
                unsafe { CFRelease(self.runloop.0.cast()) };
            }
        }
    }

    #[derive(Default)]
    pub(super) enum ActiveHotkey {
        #[default]
        None,
        Carbon(CarbonRegistration),
        FnTap(FnTapRegistration),
    }

    impl ActiveHotkey {
        pub(super) fn clear(self) {
            match self {
                Self::None => {}
                Self::Carbon(reg) => reg.unregister(),
                Self::FnTap(reg) => reg.unregister(),
            }
        }
    }

    #[derive(Default)]
    pub(super) struct RegistrarState {
        pub(super) active: ActiveHotkey,
        pub(super) spec: Option<HotkeySpec>,
        pub(super) callback: Option<HotkeyCallback>,
        pub(super) generation: u64,
        pub(super) closed: bool,
    }

    impl RegistrarState {
        pub(super) fn detach_for_update(
            &mut self,
        ) -> (ActiveHotkey, Option<(HotkeySpec, HotkeyCallback)>) {
            let active = std::mem::take(&mut self.active);
            let spec = self.spec.take();
            let cb = self.callback.take();
            (active, spec.zip(cb))
        }

        pub(super) fn take_active(&mut self) -> ActiveHotkey {
            self.spec = None;
            self.callback = None;
            std::mem::take(&mut self.active)
        }
    }

    pub(super) fn register_carbon(
        spec: HotkeySpec,
        callback: HotkeyCallback,
    ) -> Result<ActiveHotkey, Fault> {
        run_on_main_thread(move || {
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
            let target = unsafe { GetEventDispatcherTarget() };
            if target.is_null() {
                return Err(Fault::new(
                    "hotkey_target_unavailable",
                    "Event dispatcher target is unavailable for hotkey registration.",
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
        })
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
                    CFRetain(runloop.cast());
                    CFRunLoopAddSource(runloop, source, kCFRunLoopCommonModes);
                    CGEventTapEnable(port, true);
                }
                let _ = ready_tx.send(Ok(SendRunLoop(runloop)));
                // Bounded runloop slices prevent lost-wakeup races between stopping and runloop entry.
                while !thread_stopping.load(Ordering::Acquire) {
                    unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, 0.25, 0) };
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
