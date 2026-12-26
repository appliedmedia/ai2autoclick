// scheduler.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Deterministic click scheduler with lock-free click counting, bounded catch-up, and instant stop.

use crate::contract::{Fault, MAX_CLICKS_PER_SEC_TENTHS, ScreenPoint, interval_for_rate};
use ai2autoclick_native::clicker::{ClickDevice, ClickOutcome};
use std::{
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

/// Minimum spacing between popup sparkle notifications (30 ms: 1:1 up to 30 cps with jitter margin, ~33 fps cap at 200 cps).
pub const MIN_SPARKLE_SPACING_NANOS: u64 = 30_000_000;

/// Summary of one deterministic virtual-time scheduler poll.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PollReport {
    /// Number of real OS clicks emitted.
    pub emitted: u64,
    /// Skipped popup cursor points that should emit sparkle feedback.
    pub sparkles: Vec<ScreenPoint>,
    /// Number of clicks skipped over the menu-bar status item.
    pub skipped_status_item: u64,
}

/// Monotonic clock boundary for deterministic virtual-time testing and real-time clicking.
pub trait Clock: Send + Sync {
    /// Return monotonic nanoseconds since an arbitrary clock origin.
    fn now_nanos(&self) -> u64;
}

/// Production monotonic clock backed by `std::time::Instant`.
pub struct SystemClock {
    origin: Instant,
}

impl Default for SystemClock {
    fn default() -> Self {
        Self::new()
    }
}

impl SystemClock {
    /// Capture a process-local monotonic origin.
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Clock for SystemClock {
    fn now_nanos(&self) -> u64 {
        u64::try_from(self.origin.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }
}

/// Virtual monotonic clock for zero-sleep in-memory Cucumber scenarios.
#[derive(Default)]
pub struct VirtualClock {
    nanos: Mutex<u64>,
}

impl VirtualClock {
    /// Advance the virtual clock by `delta`.
    pub fn advance(&self, delta: Duration) {
        let mut now = self.nanos.lock().expect("virtual clock poisoned");
        *now = now.saturating_add(u64::try_from(delta.as_nanos()).unwrap_or(u64::MAX));
    }

    /// Read current virtual monotonic time in milliseconds.
    pub fn now_ms(&self) -> u64 {
        self.now_nanos() / 1_000_000
    }
}

impl Clock for VirtualClock {
    fn now_nanos(&self) -> u64 {
        *self.nanos.lock().expect("virtual clock poisoned")
    }
}

/// Pure deterministic click scheduler driven either by virtual clock steps or a live worker.
pub struct ClickScheduler {
    active: bool,
    rate_tenths: u32,
    next_due_nanos: Option<u64>,
    last_sparkle_nanos: Option<u64>,
    total_clicks: u64,
}

impl ClickScheduler {
    /// Create an idle scheduler with `initial_rate_tenths` (`0..=2000`).
    pub fn new(initial_rate_tenths: u32) -> Self {
        Self {
            active: false,
            rate_tenths: initial_rate_tenths.min(MAX_CLICKS_PER_SEC_TENTHS),
            next_due_nanos: None,
            last_sparkle_nanos: None,
            total_clicks: 0,
        }
    }

    /// Start clicking at `now_nanos`; schedules the first click immediately when rate > 0.
    pub fn start(&mut self, now_nanos: u64) {
        self.active = true;
        self.last_sparkle_nanos = None;
        self.next_due_nanos = interval_for_rate(self.rate_tenths).map(|_| now_nanos);
    }

    /// Stop clicking immediately and clear any pending schedule.
    pub fn stop(&mut self) {
        self.active = false;
        self.next_due_nanos = None;
        self.last_sparkle_nanos = None;
    }

    /// Coalesce popup sparkle notifications to at most one per `MIN_SPARKLE_SPACING_NANOS`.
    pub fn should_emit_sparkle(&mut self, now_nanos: u64) -> bool {
        let emit = self
            .last_sparkle_nanos
            .is_none_or(|prev| now_nanos.saturating_sub(prev) >= MIN_SPARKLE_SPACING_NANOS);
        if emit {
            self.last_sparkle_nanos = Some(now_nanos);
        }
        emit
    }

    /// Update the active click rate (`0` pauses cleanly while remaining active).
    pub fn set_rate(&mut self, rate_tenths: u32, now_nanos: u64) {
        self.rate_tenths = rate_tenths.min(MAX_CLICKS_PER_SEC_TENTHS);
        if !self.active {
            self.next_due_nanos = None;
            return;
        }
        match interval_for_rate(self.rate_tenths) {
            None => {
                // 0.0 clicks/sec pauses clicking cleanly without stopping the session.
                self.next_due_nanos = None;
            }
            Some(interval) => {
                let step = u64::try_from(interval.as_nanos()).unwrap_or(u64::MAX);
                self.next_due_nanos = Some(match self.next_due_nanos {
                    Some(existing) => existing.min(now_nanos.saturating_add(step)),
                    None => now_nanos,
                });
            }
        }
    }

    /// Return true when clicking is currently enabled.
    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Return the configured rate in tenths of a click per second.
    pub fn rate_tenths(&self) -> u32 {
        self.rate_tenths
    }

    /// Total clicks emitted by this scheduler instance.
    pub fn total_clicks(&self) -> u64 {
        self.total_clicks
    }

    /// Remaining wait duration until the next due click, or `None` when idle or paused (`0.0`).
    pub fn wait_duration(&self, now_nanos: u64) -> Option<Duration> {
        if !self.active {
            return None;
        }
        let due = self.next_due_nanos?;
        Some(Duration::from_nanos(due.saturating_sub(now_nanos)))
    }

    /// Emit all virtual-time clicks due up to `now_nanos` for deterministic unit tests.
    pub fn poll_due(
        &mut self,
        now_nanos: u64,
        device: &dyn ClickDevice,
    ) -> Result<PollReport, Fault> {
        if !self.active {
            return Ok(PollReport::default());
        }
        let Some(interval) = interval_for_rate(self.rate_tenths) else {
            self.next_due_nanos = None;
            return Ok(PollReport::default());
        };
        let step = u64::try_from(interval.as_nanos()).unwrap_or(u64::MAX);
        let mut report = PollReport::default();
        while let Some(due) = self.next_due_nanos {
            if due > now_nanos {
                break;
            }
            match device.emit_left_click() {
                Ok(ClickOutcome::Emitted) => {
                    self.total_clicks += 1;
                    report.emitted += 1;
                }
                Ok(ClickOutcome::SkippedInPopup(point)) => {
                    if self.should_emit_sparkle(due) {
                        report.sparkles.push(point);
                    }
                }
                Ok(ClickOutcome::SkippedInStatusItem) => {
                    report.skipped_status_item += 1;
                }
                Err(fault) => {
                    self.stop();
                    return Err(fault);
                }
            }
            self.next_due_nanos = Some(due.saturating_add(step));
        }
        Ok(report)
    }

    /// Claim at most one real-time click slot, bounding catch-up forward to `now_nanos + step` when lagging.
    ///
    /// Returning `true` authorizes the caller to emit one click OUTSIDE the scheduler lock.
    pub fn take_realtime_due(&mut self, now_nanos: u64) -> bool {
        if !self.active {
            return false;
        }
        let Some(interval) = interval_for_rate(self.rate_tenths) else {
            self.next_due_nanos = None;
            return false;
        };
        let Some(due) = self.next_due_nanos else {
            return false;
        };
        if due > now_nanos {
            return false;
        }
        let step = u64::try_from(interval.as_nanos()).unwrap_or(u64::MAX);
        let next = due.saturating_add(step);
        // Bound catch-up: if real time jumped ahead (e.g. wake or stall), jump forward instead of bursting.
        self.next_due_nanos = Some(if next <= now_nanos {
            now_nanos.saturating_add(step)
        } else {
            next
        });
        true
    }

    /// Emit at most one due real-time click with bounded catch-up (testable helper matching live worker).
    pub fn poll_due_realtime(
        &mut self,
        now_nanos: u64,
        device: &dyn ClickDevice,
    ) -> Result<Option<ClickOutcome>, Fault> {
        if !self.take_realtime_due(now_nanos) {
            return Ok(None);
        }
        match device.emit_left_click() {
            Ok(ClickOutcome::Emitted) => {
                self.total_clicks += 1;
                Ok(Some(ClickOutcome::Emitted))
            }
            Ok(outcome) => Ok(Some(outcome)),
            Err(fault) => {
                self.stop();
                Err(fault)
            }
        }
    }
}

/// Callback invoked ONLY when the live background click worker encounters a device fault.
pub type WorkerFaultReport = Arc<dyn Fn(Fault) + Send + Sync>;
/// Callback invoked when the live worker skips a click over the open popup (rate-limited to ~30fps).
pub type WorkerSparkleReport = Arc<dyn Fn(ScreenPoint) + Send + Sync>;

struct WorkerState {
    scheduler: ClickScheduler,
    stopping: bool,
}

/// Real-time background thread driving `ClickScheduler` with lock-free click counting and instant stop.
pub struct LiveClickWorker {
    state: Arc<Mutex<WorkerState>>,
    wake: Arc<Condvar>,
    active_flag: Arc<AtomicBool>,
    click_count: Arc<AtomicU64>,
    clock: Arc<dyn Clock>,
    handle: Option<JoinHandle<()>>,
}

impl LiveClickWorker {
    /// Start an idle background worker that emits clicks only while explicitly started.
    pub fn spawn(
        initial_rate_tenths: u32,
        clock: Arc<dyn Clock>,
        device: Arc<dyn ClickDevice>,
        click_count: Arc<AtomicU64>,
        on_sparkle: WorkerSparkleReport,
        on_fault: WorkerFaultReport,
    ) -> Result<Self, std::io::Error> {
        let state = Arc::new(Mutex::new(WorkerState {
            scheduler: ClickScheduler::new(initial_rate_tenths),
            stopping: false,
        }));
        let wake = Arc::new(Condvar::new());
        let active_flag = Arc::new(AtomicBool::new(false));
        let thread_state = state.clone();
        let thread_wake = wake.clone();
        let thread_active = active_flag.clone();
        let thread_clicks = click_count.clone();
        let thread_clock = clock.clone();
        let handle = thread::Builder::new()
            .name("autoclick-scheduler".into())
            .spawn(move || {
                let mut last_sparkle_nanos: Option<u64> = None;
                let mut guard = thread_state.lock().expect("scheduler worker poisoned");
                loop {
                    if guard.stopping {
                        return;
                    }
                    let now = thread_clock.now_nanos();
                    match guard.scheduler.wait_duration(now) {
                        None => {
                            last_sparkle_nanos = None;
                            guard = thread_wake.wait(guard).expect("scheduler worker poisoned");
                        }
                        Some(wait) if !wait.is_zero() => {
                            let (next, _) = thread_wake
                                .wait_timeout(guard, wait)
                                .expect("scheduler worker poisoned");
                            guard = next;
                        }
                        Some(_) => {
                            let due = guard.scheduler.take_realtime_due(now);
                            // Release WorkerState lock BEFORE calling into OS click APIs.
                            drop(guard);
                            if due && thread_active.load(Ordering::Acquire) {
                                match device.emit_left_click() {
                                    Ok(ClickOutcome::Emitted) => {
                                        thread_clicks.fetch_add(1, Ordering::AcqRel);
                                    }
                                    Ok(ClickOutcome::SkippedInPopup(point)) => {
                                        let sparkle_now = thread_clock.now_nanos();
                                        let should_emit = last_sparkle_nanos.is_none_or(|prev| {
                                            sparkle_now.saturating_sub(prev)
                                                >= MIN_SPARKLE_SPACING_NANOS
                                        });
                                        if should_emit {
                                            last_sparkle_nanos = Some(sparkle_now);
                                            on_sparkle(point);
                                        }
                                    }
                                    Ok(ClickOutcome::SkippedInStatusItem) => {}
                                    Err(fault) => {
                                        thread_active.store(false, Ordering::Release);
                                        {
                                            let mut locked = thread_state
                                                .lock()
                                                .expect("scheduler worker poisoned");
                                            locked.scheduler.stop();
                                        }
                                        on_fault(fault);
                                    }
                                }
                            }
                            guard = thread_state.lock().expect("scheduler worker poisoned");
                        }
                    }
                }
            })?;
        Ok(Self {
            state,
            wake,
            active_flag,
            click_count,
            clock,
            handle: Some(handle),
        })
    }

    /// Start emitting clicks immediately on the worker thread.
    pub fn start(&self) {
        self.active_flag.store(true, Ordering::Release);
        let mut guard = self.state.lock().expect("scheduler worker poisoned");
        guard.scheduler.start(self.clock.now_nanos());
        self.wake.notify_one();
    }

    /// Stop emitting clicks immediately (sets atomic flag first so in-flight wakeups halt instantaneously).
    pub fn stop(&self) {
        self.active_flag.store(false, Ordering::Release);
        let mut guard = self.state.lock().expect("scheduler worker poisoned");
        guard.scheduler.stop();
        self.wake.notify_one();
    }

    /// Update click rate immediately on the worker thread.
    pub fn set_rate(&self, rate_tenths: u32) {
        let mut guard = self.state.lock().expect("scheduler worker poisoned");
        guard
            .scheduler
            .set_rate(rate_tenths, self.clock.now_nanos());
        self.wake.notify_one();
    }

    /// Return current lock-free click count observed by this worker.
    pub fn total_clicks(&self) -> u64 {
        self.click_count.load(Ordering::Acquire)
    }

    /// Shut down and join the background worker thread cleanly (caller MUST NOT hold `OwnerState` lock).
    pub fn shutdown(&mut self) {
        self.active_flag.store(false, Ordering::Release);
        {
            let mut guard = self.state.lock().expect("scheduler worker poisoned");
            guard.scheduler.stop();
            guard.stopping = true;
            self.wake.notify_one();
        }
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

impl Drop for LiveClickWorker {
    fn drop(&mut self) {
        self.shutdown();
    }
}
// end scheduler.rs
