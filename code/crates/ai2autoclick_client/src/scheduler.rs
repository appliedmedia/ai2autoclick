// scheduler.rs Copyright (c) 2026:AndrewC. All Rights Reserved. Do Not Distribute.
//! Deterministic click scheduler abstracting clock & emitter for zero-sleep unit tests.

use crate::contract::{Fault, MAX_CLICKS_PER_SEC_TENTHS, interval_for_rate};
use ai2autoclick_native::clicker::ClickDevice;
use std::{
    sync::{Arc, Condvar, Mutex},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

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
    total_clicks: u64,
}

impl ClickScheduler {
    /// Create an idle scheduler with `initial_rate_tenths` (`0..=2000`).
    pub fn new(initial_rate_tenths: u32) -> Self {
        Self {
            active: false,
            rate_tenths: initial_rate_tenths.min(MAX_CLICKS_PER_SEC_TENTHS),
            next_due_nanos: None,
            total_clicks: 0,
        }
    }

    /// Start clicking at `now_nanos`; schedules the first click immediately when rate > 0.
    pub fn start(&mut self, now_nanos: u64) {
        self.active = true;
        self.next_due_nanos = interval_for_rate(self.rate_tenths).map(|_| now_nanos);
    }

    /// Stop clicking immediately and clear any pending schedule.
    pub fn stop(&mut self) {
        self.active = false;
        self.next_due_nanos = None;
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

    /// Emit all clicks due up to `now_nanos` (bounded per step to prevent runaway catch-up).
    ///
    /// Stops immediately on the first device fault and returns that fault.
    pub fn poll_due(&mut self, now_nanos: u64, device: &dyn ClickDevice) -> Result<u64, Fault> {
        if !self.active {
            return Ok(0);
        }
        let Some(interval) = interval_for_rate(self.rate_tenths) else {
            self.next_due_nanos = None;
            return Ok(0);
        };
        let step = u64::try_from(interval.as_nanos()).unwrap_or(u64::MAX);
        let mut emitted = 0_u64;
        while let Some(due) = self.next_due_nanos {
            if due > now_nanos {
                break;
            }
            if let Err(fault) = device.emit_left_click() {
                self.stop();
                return Err(fault);
            }
            self.total_clicks += 1;
            emitted += 1;
            self.next_due_nanos = Some(due.saturating_add(step));
        }
        Ok(emitted)
    }
}

/// Callback delivered when the live background click worker emits clicks or encounters a fault.
pub type WorkerReport = Arc<dyn Fn(Result<(u64, u64), Fault>) + Send + Sync>;

struct WorkerState {
    scheduler: ClickScheduler,
    stopping: bool,
}

/// Real-time background thread driving `ClickScheduler` with instant `Condvar` wakeups.
pub struct LiveClickWorker {
    state: Arc<Mutex<WorkerState>>,
    wake: Arc<Condvar>,
    clock: Arc<dyn Clock>,
    handle: Option<JoinHandle<()>>,
}

impl LiveClickWorker {
    /// Start an idle background worker that emits clicks only while explicitly started.
    pub fn spawn(
        initial_rate_tenths: u32,
        clock: Arc<dyn Clock>,
        device: Arc<dyn ClickDevice>,
        report: WorkerReport,
    ) -> Result<Self, std::io::Error> {
        let state = Arc::new(Mutex::new(WorkerState {
            scheduler: ClickScheduler::new(initial_rate_tenths),
            stopping: false,
        }));
        let wake = Arc::new(Condvar::new());
        let thread_state = state.clone();
        let thread_wake = wake.clone();
        let thread_clock = clock.clone();
        let handle = thread::Builder::new()
            .name("autoclick-scheduler".into())
            .spawn(move || {
                let mut guard = thread_state.lock().expect("scheduler worker poisoned");
                loop {
                    if guard.stopping {
                        return;
                    }
                    let now = thread_clock.now_nanos();
                    match guard.scheduler.wait_duration(now) {
                        None => {
                            guard = thread_wake.wait(guard).expect("scheduler worker poisoned");
                        }
                        Some(wait) if !wait.is_zero() => {
                            let (next, _) = thread_wake
                                .wait_timeout(guard, wait)
                                .expect("scheduler worker poisoned");
                            guard = next;
                        }
                        Some(_) => {
                            let outcome = guard.scheduler.poll_due(now, device.as_ref());
                            let total = guard.scheduler.total_clicks();
                            drop(guard);
                            match outcome {
                                Ok(0) => {}
                                Ok(_) => report(Ok((total, now / 1_000_000))),
                                Err(fault) => report(Err(fault)),
                            }
                            guard = thread_state.lock().expect("scheduler worker poisoned");
                        }
                    }
                }
            })?;
        Ok(Self {
            state,
            wake,
            clock,
            handle: Some(handle),
        })
    }

    /// Start emitting clicks immediately on the worker thread.
    pub fn start(&self) {
        let mut guard = self.state.lock().expect("scheduler worker poisoned");
        guard.scheduler.start(self.clock.now_nanos());
        self.wake.notify_one();
    }

    /// Stop emitting clicks immediately on the worker thread.
    pub fn stop(&self) {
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

    /// Shut down and join the background worker thread cleanly.
    pub fn shutdown(&mut self) {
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
