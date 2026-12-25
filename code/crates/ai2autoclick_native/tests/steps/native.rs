// native.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Fast in-memory Cucumber unit tests for `ai2autoclick_native`.

use ai2autoclick_backend::contract::{Fault, HotkeySpec};
use ai2autoclick_native::{
    accessibility::AccessibilityApi,
    clicker::{ClickDevice, GatedClickDevice},
    hotkey::{HotkeyCallback, HotkeyRegistrar},
    identity::readable_log_path_at,
    launch::launch_owner,
};
use cucumber::{World, given, then, when};
use std::{
    path::Path,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

struct MockAccessibility {
    trusted: AtomicBool,
    prompts: AtomicUsize,
}

impl MockAccessibility {
    fn new(trusted: bool) -> Self {
        Self {
            trusted: AtomicBool::new(trusted),
            prompts: AtomicUsize::new(0),
        }
    }
}

impl AccessibilityApi for MockAccessibility {
    fn is_trusted(&self) -> bool {
        self.trusted.load(Ordering::Acquire)
    }

    fn request_prompt(&self) -> bool {
        self.prompts.fetch_add(1, Ordering::AcqRel);
        self.trusted.load(Ordering::Acquire)
    }
}

struct MockClickDevice {
    clicks: AtomicUsize,
}

impl MockClickDevice {
    fn new() -> Self {
        Self {
            clicks: AtomicUsize::new(0),
        }
    }
}

impl ClickDevice for MockClickDevice {
    fn emit_left_click(&self) -> Result<(), Fault> {
        self.clicks.fetch_add(1, Ordering::AcqRel);
        Ok(())
    }
}

#[derive(Default)]
struct MockHotkeyRegistrar {
    history: Mutex<Vec<Option<HotkeySpec>>>,
    callback: Mutex<Option<HotkeyCallback>>,
}

impl HotkeyRegistrar for MockHotkeyRegistrar {
    fn register(&self, spec: Option<HotkeySpec>, on_trigger: HotkeyCallback) -> Result<(), Fault> {
        if let Some(ref hotkey) = spec {
            hotkey.validate()?;
        }
        self.history.lock().expect("lock").push(spec.clone());
        *self.callback.lock().expect("lock") = spec.map(|_| on_trigger);
        Ok(())
    }

    fn unregister(&self) {
        self.history.lock().expect("lock").push(None);
        *self.callback.lock().expect("lock") = None;
    }
}

impl MockHotkeyRegistrar {
    fn fire(&self) {
        if let Some(callback) = self.callback.lock().expect("lock").clone() {
            callback();
        }
    }
}

#[derive(World)]
struct NativeWorld {
    accessibility: Arc<MockAccessibility>,
    raw_device: Arc<MockClickDevice>,
    last_fault: Option<String>,
    registrar: MockHotkeyRegistrar,
    callback_hits: Arc<AtomicUsize>,
    formatted_log: String,
}

impl std::fmt::Debug for NativeWorld {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("NativeWorld")
            .field("last_fault", &self.last_fault)
            .finish()
    }
}

impl Default for NativeWorld {
    fn default() -> Self {
        Self {
            accessibility: Arc::new(MockAccessibility::new(false)),
            raw_device: Arc::new(MockClickDevice::new()),
            last_fault: None,
            registrar: MockHotkeyRegistrar::default(),
            callback_hits: Arc::new(AtomicUsize::new(0)),
            formatted_log: String::new(),
        }
    }
}

#[given("Accessibility trust is denied")]
fn trust_denied(world: &mut NativeWorld) {
    world.accessibility.trusted.store(false, Ordering::Release);
}

#[given("Accessibility trust is granted")]
fn trust_granted(world: &mut NativeWorld) {
    world.accessibility.trusted.store(true, Ordering::Release);
}

#[when("the gated click device emits a left click")]
fn emit_gated_click(world: &mut NativeWorld) {
    let gated = GatedClickDevice::new(world.accessibility.clone(), world.raw_device.clone());
    world.last_fault = gated.emit_left_click().err().map(|fault| fault.fault_code);
}

#[then(expr = "zero synthetic clicks are delivered and the fault is {string}")]
fn assert_blocked_click(world: &mut NativeWorld, code: String) {
    assert_eq!(world.raw_device.clicks.load(Ordering::Acquire), 0);
    assert_eq!(world.last_fault.as_deref(), Some(code.as_str()));
}

#[then("exactly 1 synthetic click is delivered without error")]
fn assert_delivered_click(world: &mut NativeWorld) {
    assert_eq!(world.raw_device.clicks.load(Ordering::Acquire), 1);
    assert_eq!(world.last_fault, None);
}

#[when("non-prompting trust is checked twice")]
fn check_trust_twice(world: &mut NativeWorld) {
    let _ = world.accessibility.is_trusted();
    let _ = world.accessibility.is_trusted();
}

#[then("the prompt counter remains 0")]
fn assert_zero_prompts(world: &mut NativeWorld) {
    assert_eq!(world.accessibility.prompts.load(Ordering::Acquire), 0);
}

#[when("explicit Accessibility prompt is requested")]
fn request_prompt(world: &mut NativeWorld) {
    let _ = world.accessibility.request_prompt();
}

#[then("the prompt counter is 1")]
fn assert_one_prompt(world: &mut NativeWorld) {
    assert_eq!(world.accessibility.prompts.load(Ordering::Acquire), 1);
}

#[when("I register the default hotkey, replace it with an fn-key combo, and clear it")]
fn register_replace_clear(world: &mut NativeWorld) {
    let noop: HotkeyCallback = Arc::new(|| {});
    world
        .registrar
        .register(Some(HotkeySpec::default_hotkey()), noop.clone())
        .expect("register default");
    let fn_combo = HotkeySpec {
        cmd: false,
        ctrl: false,
        shift: false,
        opt: false,
        fn_key: true,
        key_code: 97,
        key_label: "F6".into(),
    };
    world
        .registrar
        .register(Some(fn_combo), noop)
        .expect("register fn combo");
    world.registrar.unregister();
}

#[then("the registrar records the default hotkey, the fn-key combo, and then none")]
fn assert_registrar_history(world: &mut NativeWorld) {
    let history = world.registrar.history.lock().expect("lock");
    assert_eq!(history.len(), 3);
    assert_eq!(
        history[0].as_ref().map(HotkeySpec::display).as_deref(),
        Some("⌃⌥C")
    );
    assert_eq!(
        history[1].as_ref().map(HotkeySpec::display).as_deref(),
        Some("🌐F6")
    );
    assert_eq!(history[2], None);
}

#[when("I register the default hotkey and simulate a trigger")]
fn trigger_hotkey(world: &mut NativeWorld) {
    let hits = world.callback_hits.clone();
    world
        .registrar
        .register(
            Some(HotkeySpec::default_hotkey()),
            Arc::new(move || {
                hits.fetch_add(1, Ordering::AcqRel);
            }),
        )
        .expect("register");
    world.registrar.fire();
}

#[then("the callback count is 1")]
fn assert_callback_count(world: &mut NativeWorld) {
    assert_eq!(world.callback_hits.load(Ordering::Acquire), 1);
}

#[when("I format a readable log path for a fixed UTC instant")]
fn format_log_path(world: &mut NativeWorld) {
    let path = readable_log_path_at(Path::new("/tmp"), 1_798_170_706).expect("log path");
    world.formatted_log = path.to_string_lossy().into_owned();
}

#[then(expr = "the path ends with {string} under {string}")]
fn assert_log_path(world: &mut NativeWorld, suffix: String, parent: String) {
    assert!(
        world.formatted_log.ends_with(&suffix),
        "unexpected log path: {}",
        world.formatted_log
    );
    assert!(
        world.formatted_log.contains(&parent),
        "missing parent in log path: {}",
        world.formatted_log
    );
}

#[when("I attempt to launch a non-app path")]
fn launch_bad_path(world: &mut NativeWorld) {
    world.last_fault = launch_owner(Path::new("relative/not-an-app"))
        .err()
        .map(|fault| fault.fault_code);
}

#[then(expr = "bundle launch fails with {string}")]
fn assert_launch_fault(world: &mut NativeWorld, code: String) {
    assert_eq!(world.last_fault.as_deref(), Some(code.as_str()));
}

fn main() {
    futures::executor::block_on(NativeWorld::run("tests/features/native.feature"));
}
// end native.rs
