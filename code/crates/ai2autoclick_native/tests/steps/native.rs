// native.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Fast Cucumber checks exercising real macOS native-seam helpers without prompting or posting clicks.

use ai2autoclick_backend::contract::{Fault, HotkeySpec};
use ai2autoclick_native::{
    accessibility::{ACCESSIBILITY_SETTINGS_URL, AccessibilityApi, SystemAccessibility},
    clicker::{
        ClickDevice, ClickExclusion, ClickOutcome, GatedClickDevice, ScreenPoint, ScreenRect,
        UiSurfaces,
    },
    hotkey::{HotkeyRegistrar, SystemHotkeyRegistrar},
    identity::{readable_log_path_at, runtime_directory},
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

    fn request_prompt(&self) -> Result<bool, Fault> {
        Ok(self.trusted.load(Ordering::Acquire))
    }
}

struct CountingClickDevice {
    clicks: AtomicUsize,
    cursor_reads: AtomicUsize,
    cursor: Mutex<ScreenPoint>,
    last_emitted_at: Mutex<Option<ScreenPoint>>,
}

impl CountingClickDevice {
    fn new() -> Self {
        Self {
            clicks: AtomicUsize::new(0),
            cursor_reads: AtomicUsize::new(0),
            cursor: Mutex::new(ScreenPoint { x: 500.0, y: 500.0 }),
            last_emitted_at: Mutex::new(None),
        }
    }

    fn set_cursor(&self, point: ScreenPoint) {
        *self.cursor.lock().expect("cursor lock") = point;
    }
}

impl ClickDevice for CountingClickDevice {
    fn cursor_location(&self) -> Result<ScreenPoint, Fault> {
        self.cursor_reads.fetch_add(1, Ordering::AcqRel);
        Ok(*self.cursor.lock().expect("cursor lock"))
    }

    fn emit_left_click_at(&self, point: ScreenPoint) -> Result<ClickOutcome, Fault> {
        self.clicks.fetch_add(1, Ordering::AcqRel);
        *self.last_emitted_at.lock().expect("emitted lock") = Some(point);
        Ok(ClickOutcome::Emitted)
    }

    fn emit_left_click(&self) -> Result<ClickOutcome, Fault> {
        let point = self.cursor_location()?;
        self.emit_left_click_at(point)
    }
}

#[derive(World)]
struct NativeWorld {
    accessibility: Arc<ToggleAccessibility>,
    raw_device: Arc<CountingClickDevice>,
    exclusion: ClickExclusion,
    registrar: SystemHotkeyRegistrar,
    last_outcome: Option<ClickOutcome>,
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
            exclusion: ClickExclusion::new(),
            registrar: SystemHotkeyRegistrar::new(),
            last_outcome: None,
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
    world.exclusion.update(UiSurfaces::default());
}

#[given("Accessibility trust is granted")]
fn trust_granted(world: &mut NativeWorld) {
    world.accessibility.trusted.store(true, Ordering::Release);
    world.exclusion.update(UiSurfaces::default());
}

#[given(expr = "popup surface covers x {float} y {float} width {float} height {float}")]
fn set_popup_surface(world: &mut NativeWorld, x: f64, y: f64, width: f64, height: f64) {
    let mut surfaces = world.exclusion.snapshot();
    surfaces.popup = Some(ScreenRect {
        x,
        y,
        width,
        height,
    });
    world.exclusion.update(surfaces);
}

#[given(expr = "status item surface covers x {float} y {float} width {float} height {float}")]
fn set_status_item_surface(world: &mut NativeWorld, x: f64, y: f64, width: f64, height: f64) {
    let mut surfaces = world.exclusion.snapshot();
    surfaces.status_item = Some(ScreenRect {
        x,
        y,
        width,
        height,
    });
    world.exclusion.update(surfaces);
}

#[given(expr = "cursor is at x {float} y {float}")]
fn set_cursor(world: &mut NativeWorld, x: f64, y: f64) {
    world.raw_device.set_cursor(ScreenPoint { x, y });
}

#[when("the gated click device emits a left click")]
fn emit_gated_click(world: &mut NativeWorld) {
    let gated = GatedClickDevice::with_exclusion(
        world.accessibility.clone(),
        world.raw_device.clone(),
        world.exclusion.clone(),
    );
    match gated.emit_left_click() {
        Ok(outcome) => {
            world.last_outcome = Some(outcome);
            world.last_fault = None;
        }
        Err(fault) => {
            world.last_outcome = None;
            world.last_fault = Some(fault.fault_code);
        }
    }
}

#[then(expr = "zero synthetic clicks are delivered and the fault is {string}")]
fn assert_blocked_click(world: &mut NativeWorld, code: String) {
    assert_eq!(world.raw_device.clicks.load(Ordering::Acquire), 0);
    assert_eq!(world.last_fault.as_deref(), Some(code.as_str()));
}

#[then("exactly 1 synthetic click is delivered without error")]
fn assert_delivered_click(world: &mut NativeWorld) {
    assert_eq!(world.raw_device.clicks.load(Ordering::Acquire), 1);
    assert_eq!(world.raw_device.cursor_reads.load(Ordering::Acquire), 1);
    assert_eq!(world.last_outcome, Some(ClickOutcome::Emitted));
    assert_eq!(world.last_fault, None);
}

#[then(
    expr = "zero synthetic clicks are delivered and outcome is SkippedInPopup at x {float} y {float}"
)]
fn assert_skipped_in_popup(world: &mut NativeWorld, x: f64, y: f64) {
    assert_eq!(world.raw_device.clicks.load(Ordering::Acquire), 0);
    assert_eq!(world.raw_device.cursor_reads.load(Ordering::Acquire), 1);
    assert_eq!(
        world.last_outcome,
        Some(ClickOutcome::SkippedInPopup(ScreenPoint { x, y }))
    );
    assert_eq!(world.last_fault, None);
}

#[then("zero synthetic clicks are delivered and outcome is SkippedInStatusItem")]
fn assert_skipped_in_status_item(world: &mut NativeWorld) {
    assert_eq!(world.raw_device.clicks.load(Ordering::Acquire), 0);
    assert_eq!(world.raw_device.cursor_reads.load(Ordering::Acquire), 1);
    assert_eq!(world.last_outcome, Some(ClickOutcome::SkippedInStatusItem));
    assert_eq!(world.last_fault, None);
}

#[when("the real SystemAccessibility non-prompting trust probe runs")]
fn probe_real_accessibility(world: &mut NativeWorld) {
    assert_eq!(
        ACCESSIBILITY_SETTINGS_URL,
        "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
    );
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
