// scheduler.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Fast in-memory virtual-clock Cucumber scenarios for `ClickScheduler`.

use ai2autoclick_client::{
    contract::{Fault, ScreenPoint},
    scheduler::{ClickScheduler, Clock, LiveClickWorker, VirtualClock},
};
use ai2autoclick_native::clicker::{ClickDevice, ClickOutcome};
use cucumber::{World, given, then, when};
use std::{
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicU64, AtomicUsize, Ordering},
    },
    time::Duration,
};

struct CountingDevice {
    clicks: AtomicU64,
    fail_code: Option<&'static str>,
    skip_popup: bool,
}

impl CountingDevice {
    fn ok() -> Self {
        Self {
            clicks: AtomicU64::new(0),
            fail_code: None,
            skip_popup: false,
        }
    }

    fn popup_skipping() -> Self {
        Self {
            clicks: AtomicU64::new(0),
            fail_code: None,
            skip_popup: true,
        }
    }

    fn failing(code: &'static str) -> Self {
        Self {
            clicks: AtomicU64::new(0),
            fail_code: Some(code),
            skip_popup: false,
        }
    }
}

impl ClickDevice for CountingDevice {
    fn emit_left_click(&self) -> Result<ClickOutcome, Fault> {
        if let Some(code) = self.fail_code {
            return Err(Fault::new(code, "Simulated click device fault.", true));
        }
        if self.skip_popup {
            return Ok(ClickOutcome::SkippedInPopup(ScreenPoint {
                x: 180.0,
                y: 150.0,
            }));
        }
        self.clicks.fetch_add(1, Ordering::AcqRel);
        Ok(ClickOutcome::Emitted)
    }
}

struct VirtualSteppingPopupDevice {
    clock: Arc<VirtualClock>,
    step_nanos: u64,
    limit: usize,
    seen: AtomicUsize,
    done: (Mutex<bool>, Condvar),
}

impl VirtualSteppingPopupDevice {
    fn new(clock: Arc<VirtualClock>, step_nanos: u64, limit: usize) -> Self {
        Self {
            clock,
            step_nanos,
            limit,
            seen: AtomicUsize::new(0),
            done: (Mutex::new(false), Condvar::new()),
        }
    }

    fn wait_done(&self) {
        let mut finished = self.done.0.lock().expect("done lock");
        while !*finished {
            finished = self.done.1.wait(finished).expect("done condvar");
        }
    }
}

impl ClickDevice for VirtualSteppingPopupDevice {
    fn emit_left_click(&self) -> Result<ClickOutcome, Fault> {
        let count = self.seen.fetch_add(1, Ordering::AcqRel) + 1;
        if count > self.limit {
            return Ok(ClickOutcome::SkippedInStatusItem);
        }
        self.clock.advance(Duration::from_nanos(self.step_nanos));
        if count == self.limit {
            let mut finished = self.done.0.lock().expect("done lock");
            *finished = true;
            self.done.1.notify_all();
        }
        Ok(ClickOutcome::SkippedInPopup(ScreenPoint {
            x: 180.0,
            y: 150.0,
        }))
    }
}

#[derive(World)]
struct SchedulerWorld {
    clock: VirtualClock,
    scheduler: ClickScheduler,
    device: CountingDevice,
    sparkles_count: usize,
    live_sparkles_30cps: usize,
    live_sparkles_200cps: usize,
    live_os_clicks: u64,
    last_error: Option<String>,
}

impl std::fmt::Debug for SchedulerWorld {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SchedulerWorld")
            .field("last_error", &self.last_error)
            .finish()
    }
}

impl Default for SchedulerWorld {
    fn default() -> Self {
        Self {
            clock: VirtualClock::default(),
            scheduler: ClickScheduler::new(100),
            device: CountingDevice::ok(),
            sparkles_count: 0,
            live_sparkles_30cps: 0,
            live_sparkles_200cps: 0,
            live_os_clicks: 0,
            last_error: None,
        }
    }
}

#[given(expr = "a scheduler at {int} tenths")]
fn given_scheduler(world: &mut SchedulerWorld, tenths: u32) {
    world.clock = VirtualClock::default();
    world.scheduler = ClickScheduler::new(tenths);
    world.device = CountingDevice::ok();
    world.sparkles_count = 0;
    world.last_error = None;
}

#[given(expr = "a popup-skipping scheduler at {int} tenths")]
fn given_popup_skipping_scheduler(world: &mut SchedulerWorld, tenths: u32) {
    world.clock = VirtualClock::default();
    world.scheduler = ClickScheduler::new(tenths);
    world.device = CountingDevice::popup_skipping();
    world.sparkles_count = 0;
    world.last_error = None;
}

#[given(expr = "a scheduler at {int} tenths with a failing click device")]
fn given_failing_scheduler(world: &mut SchedulerWorld, tenths: u32) {
    world.clock = VirtualClock::default();
    world.scheduler = ClickScheduler::new(tenths);
    world.device = CountingDevice::failing("accessibility_required");
    world.sparkles_count = 0;
    world.last_error = None;
}

#[given("the scheduler is started at 0ms")]
fn start_scheduler(world: &mut SchedulerWorld) {
    world.scheduler.start(world.clock.now_nanos());
}

#[when(expr = "virtual time advances by {int}ms and scheduler polls")]
fn advance_and_poll(world: &mut SchedulerWorld, ms: u64) {
    world.clock.advance(Duration::from_millis(ms));
    let report = world
        .scheduler
        .poll_due(world.clock.now_nanos(), &world.device)
        .expect("poll ok");
    world.sparkles_count += report.sparkles.len();
}

#[when(expr = "virtual time advances in {int}ms steps for {int} steps")]
fn step_loop(world: &mut SchedulerWorld, step_ms: u64, count: u32) {
    world
        .scheduler
        .poll_due(world.clock.now_nanos(), &world.device)
        .expect("initial poll");
    for _ in 0..count {
        world.clock.advance(Duration::from_millis(step_ms));
        world
            .scheduler
            .poll_due(world.clock.now_nanos(), &world.device)
            .expect("step poll");
    }
}

#[when(expr = "the scheduler rate changes to {int} tenths at {int}ms")]
fn change_rate_at(world: &mut SchedulerWorld, tenths: u32, ms: u64) {
    world.clock.advance(Duration::from_millis(ms));
    world.scheduler.set_rate(tenths, world.clock.now_nanos());
    world
        .scheduler
        .poll_due(world.clock.now_nanos(), &world.device)
        .expect("poll after resume");
}

#[when(expr = "the scheduler polls once, stops, and virtual time advances by {int}ms")]
fn poll_stop_advance(world: &mut SchedulerWorld, ms: u64) {
    world
        .scheduler
        .poll_due(world.clock.now_nanos(), &world.device)
        .expect("poll");
    world.scheduler.stop();
    world.clock.advance(Duration::from_millis(ms));
    world
        .scheduler
        .poll_due(world.clock.now_nanos(), &world.device)
        .expect("poll after stop");
}

#[when("the scheduler polls at 0ms")]
fn poll_now(world: &mut SchedulerWorld) {
    world.last_error = world
        .scheduler
        .poll_due(world.clock.now_nanos(), &world.device)
        .err()
        .map(|f| f.fault_code);
}

#[then(expr = "total clicks emitted is {int}")]
fn assert_clicks(world: &mut SchedulerWorld, expected: u64) {
    assert_eq!(world.scheduler.total_clicks(), expected);
    assert_eq!(world.device.clicks.load(Ordering::Acquire), expected);
}

#[then(expr = "total clicks emitted is {int} and next wait is none")]
fn assert_clicks_and_paused(world: &mut SchedulerWorld, expected: u64) {
    assert_eq!(world.scheduler.total_clicks(), expected);
    assert_eq!(world.scheduler.wait_duration(world.clock.now_nanos()), None);
}

#[then(expr = "polling fails with {string} and scheduler becomes inactive")]
fn assert_fault_stops(world: &mut SchedulerWorld, code: String) {
    assert_eq!(world.last_error.as_deref(), Some(code.as_str()));
    assert!(!world.scheduler.is_active());
}

#[when(expr = "virtual time jumps by {int}ms and real-time poll runs once")]
fn realtime_jump_poll(world: &mut SchedulerWorld, ms: u64) {
    world.clock.advance(Duration::from_millis(ms));
    world
        .scheduler
        .poll_due_realtime(world.clock.now_nanos(), &world.device)
        .expect("real-time poll ok");
}

#[then(expr = "total clicks emitted is {int} and next wait is {int}ms")]
fn assert_bounded_catchup(world: &mut SchedulerWorld, expected: u64, wait_ms: u64) {
    assert_eq!(world.scheduler.total_clicks(), expected);
    assert_eq!(
        world.scheduler.wait_duration(world.clock.now_nanos()),
        Some(Duration::from_millis(wait_ms))
    );
}

#[then(expr = "total clicks emitted is {int} and sparkles emitted is {int}")]
fn assert_clicks_and_sparkles(
    world: &mut SchedulerWorld,
    expected_clicks: u64,
    expected_sparkles: usize,
) {
    assert_eq!(world.scheduler.total_clicks(), expected_clicks);
    assert_eq!(world.device.clicks.load(Ordering::Acquire), expected_clicks);
    assert_eq!(world.sparkles_count, expected_sparkles);
    assert!(world.scheduler.is_active());
}

fn run_live_worker_sparkles(rate_tenths: u32, step_nanos: u64, clicks: usize) -> (usize, u64) {
    let clock = Arc::new(VirtualClock::default());
    let device = Arc::new(VirtualSteppingPopupDevice::new(
        clock.clone(),
        step_nanos,
        clicks,
    ));
    let click_count = Arc::new(AtomicU64::new(0));
    let sparkles = Arc::new(AtomicUsize::new(0));
    let sparkle_counter = sparkles.clone();
    let mut worker = LiveClickWorker::spawn(
        rate_tenths,
        clock,
        device.clone(),
        click_count.clone(),
        Arc::new(move |_| {
            sparkle_counter.fetch_add(1, Ordering::AcqRel);
        }),
        Arc::new(|fault| panic!("unexpected worker fault: {fault:?}")),
    )
    .expect("spawn live worker");
    worker.start();
    device.wait_done();
    worker.stop();
    worker.shutdown();
    (
        sparkles.load(Ordering::Acquire),
        click_count.load(Ordering::Acquire),
    )
}

#[when(
    "a live worker runs 10 skipped popup clicks at 300 tenths and 25 skipped popup clicks at 2000 tenths"
)]
fn run_live_worker_throttle_cases(world: &mut SchedulerWorld) {
    let (s30, c30) = run_live_worker_sparkles(300, 33_333_334, 10);
    let (s200, c200) = run_live_worker_sparkles(2000, 5_000_000, 25);
    world.live_sparkles_30cps = s30;
    world.live_sparkles_200cps = s200;
    world.live_os_clicks = c30 + c200;
}

#[then(
    "live worker sparkles are 10 at 30 clicks per second and 5 at 200 clicks per second with 0 OS clicks"
)]
fn assert_live_worker_sparkles(world: &mut SchedulerWorld) {
    assert_eq!(world.live_sparkles_30cps, 10);
    assert_eq!(world.live_sparkles_200cps, 5);
    assert_eq!(world.live_os_clicks, 0);
}

fn main() {
    futures::executor::block_on(SchedulerWorld::run("tests/features/scheduler.feature"));
}
// end scheduler.rs
