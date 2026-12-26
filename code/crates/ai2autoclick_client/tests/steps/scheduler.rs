// scheduler.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Fast in-memory virtual-clock Cucumber scenarios for `ClickScheduler`.

use ai2autoclick_client::{
    contract::Fault,
    scheduler::{ClickScheduler, Clock, VirtualClock},
};
use ai2autoclick_native::clicker::{ClickDevice, ClickOutcome};
use cucumber::{World, given, then, when};
use std::{
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

struct CountingDevice {
    clicks: AtomicU64,
    fail_code: Option<&'static str>,
}

impl CountingDevice {
    fn ok() -> Self {
        Self {
            clicks: AtomicU64::new(0),
            fail_code: None,
        }
    }

    fn failing(code: &'static str) -> Self {
        Self {
            clicks: AtomicU64::new(0),
            fail_code: Some(code),
        }
    }
}

impl ClickDevice for CountingDevice {
    fn emit_left_click(&self) -> Result<ClickOutcome, Fault> {
        if let Some(code) = self.fail_code {
            return Err(Fault::new(code, "Simulated click device fault.", true));
        }
        self.clicks.fetch_add(1, Ordering::AcqRel);
        Ok(ClickOutcome::Emitted)
    }
}

#[derive(World)]
struct SchedulerWorld {
    clock: VirtualClock,
    scheduler: ClickScheduler,
    device: CountingDevice,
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
            last_error: None,
        }
    }
}

#[given(expr = "a scheduler at {int} tenths")]
fn given_scheduler(world: &mut SchedulerWorld, tenths: u32) {
    world.clock = VirtualClock::default();
    world.scheduler = ClickScheduler::new(tenths);
    world.device = CountingDevice::ok();
    world.last_error = None;
}

#[given(expr = "a scheduler at {int} tenths with a failing click device")]
fn given_failing_scheduler(world: &mut SchedulerWorld, tenths: u32) {
    world.clock = VirtualClock::default();
    world.scheduler = ClickScheduler::new(tenths);
    world.device = CountingDevice::failing("accessibility_required");
    world.last_error = None;
}

#[given("the scheduler is started at 0ms")]
fn start_scheduler(world: &mut SchedulerWorld) {
    world.scheduler.start(world.clock.now_nanos());
}

#[when(expr = "virtual time advances by {int}ms and scheduler polls")]
fn advance_and_poll(world: &mut SchedulerWorld, ms: u64) {
    world.clock.advance(Duration::from_millis(ms));
    world
        .scheduler
        .poll_due(world.clock.now_nanos(), &world.device)
        .expect("poll ok");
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

fn main() {
    futures::executor::block_on(SchedulerWorld::run("tests/features/scheduler.feature"));
}
// end scheduler.rs
