// foundation.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Fast in-memory Cucumber sanity & foundation suite for `ai2autoclick_client`.

use ai2autoclick_client::{
    contract::{
        Accessibility, ClickRateUpdate, Clicking, Empty, Error, Fault, Hotkey,
        HotkeyCaptureOutcome, HotkeyCapturePresentation, HotkeySpec, ModifierFlags, OwnerClosed,
        ScreenPoint, ScreenRect, Settlement, StartClickingRequest, StartSource, State,
        StopClickingRequest, StopSource, ToggleClickingRequest, Ui, UiSurfaces,
    },
    runtime::{OwnerRuntime, RuntimeDeps},
    scheduler::VirtualClock,
};
use ai2autoclick_native::{
    accessibility::AccessibilityApi,
    clicker::{ClickDevice, ClickExclusion, ClickOutcome, GatedClickDevice},
    hotkey::{HotkeyCallback, HotkeyRegistrar},
};
use cucumber::{World, given, then, when};
use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicUsize, Ordering},
    },
    time::Duration,
};

struct TestAccessibility {
    trusted: AtomicBool,
    prompts: AtomicUsize,
    fail_prompt: AtomicBool,
}

impl TestAccessibility {
    fn new(trusted: bool) -> Self {
        Self {
            trusted: AtomicBool::new(trusted),
            prompts: AtomicUsize::new(0),
            fail_prompt: AtomicBool::new(false),
        }
    }
}

impl AccessibilityApi for TestAccessibility {
    fn is_trusted(&self) -> bool {
        self.trusted.load(Ordering::Acquire)
    }

    fn request_prompt(&self) -> Result<bool, Fault> {
        self.prompts.fetch_add(1, Ordering::AcqRel);
        if self.fail_prompt.load(Ordering::Acquire) {
            return Err(Fault::new(
                "accessibility_settings_open_failed",
                "Simulated System Settings open failure.",
                true,
            ));
        }
        Ok(self.trusted.load(Ordering::Acquire))
    }
}

struct TestClickDevice {
    clicks: AtomicUsize,
    cursor: Mutex<ScreenPoint>,
}

impl Default for TestClickDevice {
    fn default() -> Self {
        Self {
            clicks: AtomicUsize::new(0),
            cursor: Mutex::new(ScreenPoint { x: 500.0, y: 500.0 }),
        }
    }
}

impl TestClickDevice {
    fn set_cursor(&self, point: ScreenPoint) {
        *self.cursor.lock().expect("cursor lock") = point;
    }
}

impl ClickDevice for TestClickDevice {
    fn cursor_location(&self) -> Result<ScreenPoint, Fault> {
        Ok(*self.cursor.lock().expect("cursor lock"))
    }

    fn emit_left_click_at(&self, _point: ScreenPoint) -> Result<ClickOutcome, Fault> {
        self.clicks.fetch_add(1, Ordering::AcqRel);
        Ok(ClickOutcome::Emitted)
    }

    fn emit_left_click(&self) -> Result<ClickOutcome, Fault> {
        self.clicks.fetch_add(1, Ordering::AcqRel);
        Ok(ClickOutcome::Emitted)
    }
}

#[derive(Default)]
struct TestHotkeyRegistrar {
    active: Mutex<Option<HotkeySpec>>,
    callback: Mutex<Option<HotkeyCallback>>,
    reject_replacements: AtomicBool,
}

impl HotkeyRegistrar for TestHotkeyRegistrar {
    fn register(&self, spec: Option<HotkeySpec>, on_trigger: HotkeyCallback) -> Result<(), Fault> {
        if self.reject_replacements.load(Ordering::Acquire)
            && self.active.lock().expect("lock").is_some()
        {
            return Err(Fault::new(
                "hotkey_register_failed",
                "Simulated OS shortcut conflict.",
                true,
            ));
        }
        *self.active.lock().expect("lock") = spec.clone();
        *self.callback.lock().expect("lock") = spec.map(|_| on_trigger);
        Ok(())
    }

    fn unregister(&self) {
        *self.active.lock().expect("lock") = None;
        *self.callback.lock().expect("lock") = None;
    }

    fn active_hotkey(&self) -> Option<HotkeySpec> {
        self.active.lock().expect("lock").clone()
    }
}

impl TestHotkeyRegistrar {
    fn trigger(&self) {
        if let Some(cb) = self.callback.lock().expect("lock").clone() {
            cb();
        }
    }
}

#[derive(World)]
struct FoundationWorld {
    runtime: Option<OwnerRuntime>,
    clock: Arc<VirtualClock>,
    accessibility: Arc<TestAccessibility>,
    clicks: Arc<TestClickDevice>,
    registrar: Arc<TestHotkeyRegistrar>,
    last_settlement: Arc<Mutex<Option<Settlement>>>,
    last_capture: Arc<Mutex<Option<HotkeyCapturePresentation>>>,
    last_fault: Arc<Mutex<Option<Fault>>>,
    error_events: Arc<AtomicUsize>,
    closed: Arc<Mutex<Option<OwnerClosed>>>,
    sparkles: Arc<Mutex<Vec<ScreenPoint>>>,
    surfaces: UiSurfaces,
}

impl std::fmt::Debug for FoundationWorld {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FoundationWorld").finish()
    }
}

impl Default for FoundationWorld {
    fn default() -> Self {
        Self {
            runtime: None,
            clock: Arc::new(VirtualClock::default()),
            accessibility: Arc::new(TestAccessibility::new(true)),
            clicks: Arc::new(TestClickDevice::default()),
            registrar: Arc::new(TestHotkeyRegistrar::default()),
            last_settlement: Arc::new(Mutex::new(None)),
            last_capture: Arc::new(Mutex::new(None)),
            last_fault: Arc::new(Mutex::new(None)),
            error_events: Arc::new(AtomicUsize::new(0)),
            closed: Arc::new(Mutex::new(None)),
            sparkles: Arc::new(Mutex::new(Vec::new())),
            surfaces: UiSurfaces::default(),
        }
    }
}

impl FoundationWorld {
    fn setup(&mut self, trusted: bool, reject_hotkey_replacements: bool) {
        self.clock = Arc::new(VirtualClock::default());
        self.accessibility = Arc::new(TestAccessibility::new(trusted));
        self.clicks = Arc::new(TestClickDevice::default());
        self.registrar = Arc::new(TestHotkeyRegistrar::default());
        self.registrar
            .reject_replacements
            .store(reject_hotkey_replacements, Ordering::Release);
        self.last_settlement = Arc::new(Mutex::new(None));
        self.last_capture = Arc::new(Mutex::new(None));
        self.last_fault = Arc::new(Mutex::new(None));
        self.error_events = Arc::new(AtomicUsize::new(0));
        self.closed = Arc::new(Mutex::new(None));
        self.sparkles = Arc::new(Mutex::new(Vec::new()));
        self.surfaces = UiSurfaces::default();

        let exclusion = ClickExclusion::new();
        let gated = Arc::new(GatedClickDevice::with_exclusion(
            self.accessibility.clone(),
            self.clicks.clone(),
            exclusion.clone(),
        ));
        let sparkle_slot = self.sparkles.clone();
        let runtime = OwnerRuntime::start(RuntimeDeps {
            accessibility: self.accessibility.clone(),
            click_device: gated,
            click_exclusion: exclusion,
            hotkey_registrar: self.registrar.clone(),
            clock: self.clock.clone(),
            journal: None,
            sparkle_observer: Some(Arc::new(move |point| {
                sparkle_slot.lock().expect("lock").push(point);
            })),
            spawn_click_worker: false,
        })
        .expect("start owner runtime");

        let settlement_slot = self.last_settlement.clone();
        runtime
            .registry()
            .observe_action::<Clicking::Session::Request::End>(move |settlement, _| {
                *settlement_slot.lock().expect("lock") = Some(settlement);
            });
        let capture_slot = self.last_capture.clone();
        runtime
            .registry()
            .observe_action::<Hotkey::Capture::State::Update>(move |capture, _| {
                *capture_slot.lock().expect("lock") = Some(capture);
            });
        let fault_slot = self.last_fault.clone();
        let error_counter = self.error_events.clone();
        runtime
            .registry()
            .observe_action::<Error::Native::Accessibility::Raise>(move |fault, _| {
                error_counter.fetch_add(1, Ordering::AcqRel);
                *fault_slot.lock().expect("lock") = Some(fault);
            });
        let validation_counter = self.error_events.clone();
        runtime
            .registry()
            .observe_action::<Error::Dispatch::Validation::Raise>(move |_, _| {
                validation_counter.fetch_add(1, Ordering::AcqRel);
            });
        let closed_slot = self.closed.clone();
        runtime
            .registry()
            .observe_action::<Clicking::Session::Quit::End>(move |closed, _| {
                *closed_slot.lock().expect("lock") = Some(closed);
            });

        self.runtime = Some(runtime);
    }

    fn runtime(&self) -> &OwnerRuntime {
        self.runtime.as_ref().expect("runtime initialized")
    }
}

#[given("an in-memory owner with Accessibility trusted")]
fn owner_trusted(world: &mut FoundationWorld) {
    world.setup(true, false);
}

#[given("an in-memory owner with Accessibility denied")]
fn owner_denied(world: &mut FoundationWorld) {
    world.setup(false, false);
}

#[given("an in-memory owner whose hotkey registrar rejects replacement shortcuts")]
fn owner_rejecting_hotkey(world: &mut FoundationWorld) {
    world.setup(true, true);
}

#[given("an in-memory owner whose Accessibility prompt fails to open System Settings")]
fn owner_failing_prompt(world: &mut FoundationWorld) {
    world.setup(false, false);
    world
        .accessibility
        .fail_prompt
        .store(true, Ordering::Release);
}

#[then(expr = "the owner status is off at rate 1.0 with hotkey {string}")]
fn assert_default_off(world: &mut FoundationWorld, hotkey: String) {
    let status = world.runtime().status();
    assert_eq!(status.is_on, Some(false));
    assert_eq!(status.state, State::Off);
    assert_eq!(status.clicks_per_sec_tenths, 10);
    assert_eq!(status.clicks_per_sec, 1.0);
    assert_eq!(
        status.hotkey.as_ref().map(HotkeySpec::display).as_deref(),
        Some(hotkey.as_str())
    );
}

#[given("clicking is started via the global hotkey")]
#[when("the global hotkey triggers")]
fn hotkey_triggers(world: &mut FoundationWorld) {
    world.registrar.trigger();
}

#[then(expr = "the owner status is on and advancing virtual time by {int}ms emits {int} clicks")]
fn assert_on_and_clicks(world: &mut FoundationWorld, ms: u64, expected: u64) {
    let status = world.runtime().status();
    assert_eq!(status.is_on, Some(true));
    assert_eq!(status.state, State::On);
    world.clock.advance(Duration::from_millis(ms));
    let emitted = world.runtime().step_scheduler().expect("step scheduler");
    assert_eq!(emitted, expected);
}

#[then(expr = "the owner enters error state with fault {string} and emits 0 clicks")]
fn assert_error_no_clicks(world: &mut FoundationWorld, code: String) {
    let status = world.runtime().status();
    assert_eq!(status.state, State::Error);
    assert_eq!(status.is_on, None);
    let fault = world.last_fault.lock().expect("lock");
    assert_eq!(
        fault.as_ref().map(|f| f.fault_code.as_str()),
        Some(code.as_str())
    );
    world.clock.advance(Duration::from_millis(500));
    let emitted = world.runtime().step_scheduler().expect("step");
    assert_eq!(emitted, 0);
    assert_eq!(world.clicks.clicks.load(Ordering::Acquire), 0);
}

#[when("the menu-bar icon is clicked")]
fn click_menubar(world: &mut FoundationWorld) {
    world
        .runtime()
        .registry()
        .emit::<Clicking::Session::Stop::Begin>(StopClickingRequest {
            source: StopSource::MenuBar,
        });
}

#[then(
    expr = "the owner status is off and advancing virtual time by {int}ms emits 0 additional clicks"
)]
#[then(expr = "the owner status remains off and advancing virtual time by {int}ms emits 0 clicks")]
fn assert_off_zero_clicks(world: &mut FoundationWorld, ms: u64) {
    let status = world.runtime().status();
    assert_eq!(status.is_on, Some(false));
    assert_eq!(status.state, State::Off);
    let before = world.clicks.clicks.load(Ordering::Acquire);
    world.clock.advance(Duration::from_millis(ms));
    let emitted = world.runtime().step_scheduler().expect("step");
    assert_eq!(emitted, 0);
    assert_eq!(world.clicks.clicks.load(Ordering::Acquire), before);
}

#[given(expr = "the click rate is set to {int} tenths")]
#[when(expr = "the click rate is set to {int} tenths")]
fn set_rate(world: &mut FoundationWorld, tenths: u32) {
    world
        .runtime()
        .registry()
        .emit::<Clicking::Rate::Set::Begin>(ClickRateUpdate::Tenths {
            clicks_per_sec_tenths: tenths,
            clamp: false,
        });
}

#[when("clicking is started via MCP")]
fn start_via_mcp(world: &mut FoundationWorld) {
    world
        .runtime()
        .registry()
        .emit::<Clicking::Session::Start::Begin>(StartClickingRequest {
            source: StartSource::Mcp,
            clicks_per_sec_tenths: None,
        });
}

#[then(expr = "advancing virtual time by {int}ms emits {int} clicks")]
fn advance_and_count(world: &mut FoundationWorld, ms: u64, expected: u64) {
    world.clock.advance(Duration::from_millis(ms));
    let emitted = world.runtime().step_scheduler().expect("step");
    assert_eq!(emitted, expected);
}

#[when(expr = "a UI rate update requests {int} tenths")]
fn ui_rate_update(world: &mut FoundationWorld, tenths: u32) {
    world
        .runtime()
        .registry()
        .emit::<Clicking::Rate::Set::Begin>(ClickRateUpdate::Tenths {
            clicks_per_sec_tenths: tenths,
            clamp: true,
        });
}

#[then(expr = "the configured rate is clamped to {int} tenths")]
fn assert_clamped_rate(world: &mut FoundationWorld, expected: u32) {
    assert_eq!(world.runtime().status().clicks_per_sec_tenths, expected);
}

#[when(expr = "an MCP rate update requests {int} tenths")]
fn mcp_rate_update(world: &mut FoundationWorld, tenths: u32) {
    world
        .runtime()
        .registry()
        .emit::<Clicking::Rate::Set::Begin>(ClickRateUpdate::Tenths {
            clicks_per_sec_tenths: tenths,
            clamp: false,
        });
}

#[then(expr = "the request settles with error {string}")]
fn assert_settlement_error(world: &mut FoundationWorld, code: String) {
    let settlement = world.last_settlement.lock().expect("lock");
    let error = settlement
        .as_ref()
        .and_then(|s| s.result.error.as_ref())
        .expect("expected settlement error");
    assert_eq!(error.fault_code, code);
}

#[when("hotkey capture begins and cmd plus shift are held")]
fn capture_modifiers(world: &mut FoundationWorld) {
    world
        .runtime()
        .registry()
        .emit::<Hotkey::Capture::Shortcut::Begin>(Empty {});
    world
        .runtime()
        .registry()
        .emit::<Hotkey::Capture::Shortcut::Progress>(ModifierFlags {
            cmd: true,
            shift: true,
            ..ModifierFlags::default()
        });
}

#[then(expr = "capture displays {string} without italics")]
fn assert_capture_live(world: &mut FoundationWorld, expected: String) {
    let capture = world.last_capture.lock().expect("lock");
    let (label, italic) = capture.as_ref().expect("capture state").button_value();
    assert_eq!(label, expected);
    assert!(!italic);
}

#[when(expr = "hotkey capture commits cmd plus shift plus {string}")]
fn capture_commit(world: &mut FoundationWorld, key: String) {
    world
        .runtime()
        .registry()
        .emit::<Hotkey::Capture::Shortcut::End>(HotkeyCaptureOutcome::Committed {
            hotkey: HotkeySpec {
                cmd: true,
                ctrl: false,
                shift: true,
                opt: false,
                fn_key: false,
                key_code: 40,
                key_label: key,
            },
        });
}

#[then(expr = "the active hotkey becomes {string} and capture exits")]
fn assert_hotkey_committed(world: &mut FoundationWorld, expected: String) {
    assert_eq!(
        world
            .runtime()
            .status()
            .hotkey
            .as_ref()
            .map(HotkeySpec::display)
            .as_deref(),
        Some(expected.as_str())
    );
    let capture = world.last_capture.lock().expect("lock");
    assert!(!capture.as_ref().expect("capture").capturing);
}

#[when("hotkey capture begins and then clears")]
fn capture_clear(world: &mut FoundationWorld) {
    world
        .runtime()
        .registry()
        .emit::<Hotkey::Capture::Shortcut::Begin>(Empty {});
    world
        .runtime()
        .registry()
        .emit::<Hotkey::Capture::Shortcut::End>(HotkeyCaptureOutcome::Cleared);
}

#[then(expr = "the active hotkey is cleared and capture displays {string} in italics")]
fn assert_hotkey_cleared(world: &mut FoundationWorld, expected: String) {
    assert_eq!(world.runtime().status().hotkey, None);
    assert_eq!(*world.registrar.active.lock().expect("lock"), None);
    let capture = world.last_capture.lock().expect("lock");
    let (label, italic) = capture.as_ref().expect("capture").button_value();
    assert_eq!(label, expected);
    assert!(italic);
}

#[when("Accessibility Query and Inspect are dispatched")]
fn accessibility_query_inspect(world: &mut FoundationWorld) {
    world
        .runtime()
        .registry()
        .emit::<Accessibility::Trust::Query::Begin>(Empty {});
    world
        .runtime()
        .registry()
        .emit::<Accessibility::Trust::Inspect::Begin>(Empty {});
}

#[when("Accessibility Install is dispatched")]
fn accessibility_install(world: &mut FoundationWorld) {
    world
        .runtime()
        .registry()
        .emit::<Accessibility::Trust::Install::Begin>(Empty {});
}

#[then(expr = "the OS Accessibility prompt count is {int}")]
fn assert_prompt_count(world: &mut FoundationWorld, expected: usize) {
    assert_eq!(
        world.accessibility.prompts.load(Ordering::Acquire),
        expected
    );
}

#[when("Quit is dispatched")]
fn dispatch_quit(world: &mut FoundationWorld) {
    world
        .runtime()
        .registry()
        .emit::<Clicking::Session::Quit::Begin>(Empty {});
}

#[then("the owner status is off, the hotkey is unregistered, and OwnerClosed is observed")]
fn assert_quit_complete(world: &mut FoundationWorld) {
    assert_eq!(world.runtime().status().is_on, Some(false));
    assert_eq!(*world.registrar.active.lock().expect("lock"), None);
    assert!(world.closed.lock().expect("lock").is_some());
}

#[when(expr = "virtual time advances by {int}ms and scheduler steps")]
fn advance_large_and_step(world: &mut FoundationWorld, ms: u64) {
    world.clock.advance(Duration::from_millis(ms));
    let _ = world.runtime().step_scheduler().expect("step 85k clicks");
}

#[then(expr = "the owner records {int} clicks and stops cleanly without action_id exhaustion")]
fn assert_large_clicks_and_stop(world: &mut FoundationWorld, expected: u64) {
    assert_eq!(world.runtime().status().click_count, expected);
    world
        .runtime()
        .registry()
        .emit::<Clicking::Session::Stop::Begin>(StopClickingRequest {
            source: StopSource::MenuBar,
        });
    let status = world.runtime().status();
    assert_eq!(status.is_on, Some(false));
    assert_eq!(status.click_count, expected);
    assert_eq!(world.error_events.load(Ordering::Acquire), 0);
}

#[when("emergency stop is triggered")]
fn trigger_emergency_stop(world: &mut FoundationWorld) {
    world.runtime().emergency_stop();
}

#[then(expr = "status hotkey and capture active hotkey both remain synchronized as {string}")]
fn assert_hotkey_sync_on_failure(world: &mut FoundationWorld, expected: String) {
    assert_eq!(
        world
            .runtime()
            .status()
            .hotkey
            .as_ref()
            .map(HotkeySpec::display)
            .as_deref(),
        Some(expected.as_str())
    );
    let capture = world.last_capture.lock().expect("lock");
    assert_eq!(
        capture
            .as_ref()
            .and_then(|c| c.active_hotkey.as_ref())
            .map(HotkeySpec::display)
            .as_deref(),
        Some(expected.as_str())
    );
}

#[when("Accessibility trust is granted and queried")]
fn grant_and_query_accessibility(world: &mut FoundationWorld) {
    world.accessibility.trusted.store(true, Ordering::Release);
    world
        .runtime()
        .registry()
        .emit::<Accessibility::Trust::Query::Begin>(Empty {});
}

#[then(
    "the owner recovers from error to off with is_on false and only one error event was dispatched"
)]
fn assert_recovered_single_error(world: &mut FoundationWorld) {
    let status = world.runtime().status();
    assert_eq!(status.state, State::Off);
    assert_eq!(status.is_on, Some(false));
    assert_eq!(world.error_events.load(Ordering::Acquire), 1);
}

#[when("the popup toggle is triggered")]
fn popup_toggle(world: &mut FoundationWorld) {
    world
        .runtime()
        .registry()
        .emit::<Clicking::Session::Toggle::Begin>(ToggleClickingRequest {
            source: StartSource::Popup,
        });
}

#[given(expr = "popup surface is at x {float} y {float} width {float} height {float}")]
fn set_popup_surface(world: &mut FoundationWorld, x: f64, y: f64, width: f64, height: f64) {
    world.surfaces.popup = Some(ScreenRect {
        x,
        y,
        width,
        height,
    });
    world
        .runtime()
        .registry()
        .emit::<Ui::Surfaces::Bounds::Update>(world.surfaces);
}

#[given(expr = "status item surface is at x {float} y {float} width {float} height {float}")]
fn set_status_item_surface(world: &mut FoundationWorld, x: f64, y: f64, width: f64, height: f64) {
    world.surfaces.status_item = Some(ScreenRect {
        x,
        y,
        width,
        height,
    });
    world
        .runtime()
        .registry()
        .emit::<Ui::Surfaces::Bounds::Update>(world.surfaces);
}

#[given(expr = "cursor moves to x {float} y {float}")]
#[when(expr = "cursor moves to x {float} y {float}")]
fn move_cursor(world: &mut FoundationWorld, x: f64, y: f64) {
    world.clicks.set_cursor(ScreenPoint { x, y });
}

#[then(
    expr = "the owner remains on with {int} OS clicks emitted and {int} sparkles observed at x {float} y {float}"
)]
fn assert_popup_sparkles(
    world: &mut FoundationWorld,
    expected_clicks: usize,
    expected_sparkles: usize,
    x: f64,
    y: f64,
) {
    let status = world.runtime().status();
    assert_eq!(status.is_on, Some(true));
    assert_eq!(status.state, State::On);
    assert_eq!(status.click_count, expected_clicks as u64);
    assert_eq!(world.clicks.clicks.load(Ordering::Acquire), expected_clicks);
    let sparkles = world.sparkles.lock().expect("lock");
    assert_eq!(sparkles.len(), expected_sparkles);
    assert!(sparkles.iter().all(|pt| *pt == ScreenPoint { x, y }));
}

#[then(
    expr = "the owner remains on with {int} OS clicks emitted and {int} total sparkles observed"
)]
fn assert_clicks_and_total_sparkles(
    world: &mut FoundationWorld,
    expected_clicks: usize,
    expected_sparkles: usize,
) {
    let status = world.runtime().status();
    assert_eq!(status.is_on, Some(true));
    assert_eq!(status.state, State::On);
    assert_eq!(status.click_count, expected_clicks as u64);
    assert_eq!(world.clicks.clicks.load(Ordering::Acquire), expected_clicks);
    assert_eq!(
        world.sparkles.lock().expect("lock").len(),
        expected_sparkles
    );
}

#[then(
    expr = "the owner remains on with {int} OS clicks, {int} coalesced sparkles, and zero error events"
)]
fn assert_coalesced_sparkles_no_errors(
    world: &mut FoundationWorld,
    expected_clicks: usize,
    expected_sparkles: usize,
) {
    let status = world.runtime().status();
    assert_eq!(status.is_on, Some(true));
    assert_eq!(status.state, State::On);
    assert_eq!(status.click_count, expected_clicks as u64);
    assert_eq!(world.clicks.clicks.load(Ordering::Acquire), expected_clicks);
    assert_eq!(
        world.sparkles.lock().expect("lock").len(),
        expected_sparkles
    );
    assert_eq!(world.error_events.load(Ordering::Acquire), 0);
}

#[then(expr = "an accessibility error {string} is observed")]
fn assert_accessibility_error_observed(world: &mut FoundationWorld, code: String) {
    let fault = world.last_fault.lock().expect("lock");
    assert_eq!(
        fault.as_ref().map(|f| f.fault_code.as_str()),
        Some(code.as_str())
    );
}

fn main() {
    futures::executor::block_on(FoundationWorld::run("tests/features/foundation.feature"));
}
// end foundation.rs
