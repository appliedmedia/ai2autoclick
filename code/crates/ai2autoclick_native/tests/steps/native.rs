// native.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Fast Cucumber checks exercising real macOS native-seam helpers without prompting or posting clicks.

use ai2autoclick_backend::contract::{Fault, HotkeySpec};
use ai2autoclick_native::{
    accessibility::{AccessibilityApi, SystemAccessibility},
    clicker::{ClickDevice, GatedClickDevice},
    hotkey::{HotkeyRegistrar, SystemHotkeyRegistrar},
    identity::{readable_log_path_at, runtime_directory},
    launch::launch_owner,
};
use cucumber::{World, given, then, when};
use std::{
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
};

struct ToggleAccessibility {
    trusted: AtomicBool,
}

impl ToggleAccessibility {
    fn new(trusted: bool) -> Self {
        Self {
            trusted: AtomicBool::new(trusted),
        }
    }
}

impl AccessibilityApi for ToggleAccessibility {
    fn is_trusted(&self) -> bool {
        self.trusted.load(Ordering::Acquire)
    }

    fn request_prompt(&self) -> bool {
        self.trusted.load(Ordering::Acquire)
    }
}

struct CountingClickDevice {
    clicks: AtomicUsize,
}

impl CountingClickDevice {
    fn new() -> Self {
        Self {
            clicks: AtomicUsize::new(0),
        }
    }
}

impl ClickDevice for CountingClickDevice {
    fn emit_left_click(&self) -> Result<(), Fault> {
        self.clicks.fetch_add(1, Ordering::AcqRel);
        Ok(())
    }
}

#[derive(World)]
struct NativeWorld {
    accessibility: Arc<ToggleAccessibility>,
    raw_device: Arc<CountingClickDevice>,
    registrar: SystemHotkeyRegistrar,
    last_fault: Option<String>,
    probe_result: Option<bool>,
    runtime_dir: String,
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
            accessibility: Arc::new(ToggleAccessibility::new(false)),
            raw_device: Arc::new(CountingClickDevice::new()),
            registrar: SystemHotkeyRegistrar::new(),
            last_fault: None,
            probe_result: None,
            runtime_dir: String::new(),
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

#[when("the real SystemAccessibility non-prompting trust probe runs")]
fn probe_real_accessibility(world: &mut NativeWorld) {
    let api = SystemAccessibility;
    world.probe_result = Some(api.is_trusted());
}

#[then("it returns a boolean trust observation without prompting")]
fn assert_probe_result(world: &mut NativeWorld) {
    assert!(world.probe_result.is_some());
}

#[when("the real SystemHotkeyRegistrar receives an invalid empty hotkey label")]
fn register_invalid_hotkey(world: &mut NativeWorld) {
    let invalid = HotkeySpec {
        cmd: true,
        ctrl: false,
        shift: false,
        opt: false,
        fn_key: false,
        key_code: 8,
        key_label: "   ".into(),
    };
    world.last_fault = world
        .registrar
        .register(Some(invalid), Arc::new(|| {}))
        .err()
        .map(|fault| fault.fault_code);
}

#[then(expr = "registration fails with {string} and active hotkey remains none")]
fn assert_invalid_hotkey_rejected(world: &mut NativeWorld, code: String) {
    assert_eq!(world.last_fault.as_deref(), Some(code.as_str()));
    assert_eq!(world.registrar.active_hotkey(), None);
}

#[when("the real SystemHotkeyRegistrar clears to none and unregisters")]
fn clear_real_registrar(world: &mut NativeWorld) {
    world
        .registrar
        .register(None, Arc::new(|| {}))
        .expect("clearing to none must succeed");
    world.registrar.unregister();
}

#[then("active hotkey is none")]
fn assert_registrar_none(world: &mut NativeWorld) {
    assert_eq!(world.registrar.active_hotkey(), None);
}

#[when("the real macOS runtime_directory helper runs")]
fn check_runtime_directory(world: &mut NativeWorld) {
    let path = runtime_directory().expect("macOS login session runtime directory");
    world.runtime_dir = path.to_string_lossy().into_owned();
}

#[then(expr = "it returns an absolute path containing {string}")]
fn assert_runtime_directory(world: &mut NativeWorld, needle: String) {
    assert!(Path::new(&world.runtime_dir).is_absolute());
    assert!(
        world.runtime_dir.contains(&needle),
        "unexpected runtime dir: {}",
        world.runtime_dir
    );
}

#[when("I format a readable log path for a fixed UTC instant")]
fn format_log_path(world: &mut NativeWorld) {
    let path = readable_log_path_at(Path::new("/tmp"), 1_798_170_706).expect("log path");
    world.formatted_log = path.to_string_lossy().into_owned();
}

#[then(expr = "the path ends with {string} under {string}")]
fn assert_log_path(world: &mut NativeWorld, suffix: String, parent: String) {
    assert!(world.formatted_log.ends_with(&suffix));
    assert!(world.formatted_log.contains(&parent));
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
