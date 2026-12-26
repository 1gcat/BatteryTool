use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use chrono::{DateTime, Local};
use cpui::Waker;
use tracing::{debug, info};

use crate::hid::BatterySource;
use crate::history::{BatteryDisplay, BatteryHistory};
use crate::protocol::{BatteryReading, BatteryState, DeviceKind};
use crate::settings::sanitize_interval;

pub const MANUAL_COOLDOWN: Duration = Duration::from_millis(2500);
pub const MAX_BACKOFF_SECONDS: u32 = 300;

#[derive(Debug, Clone)]
pub enum WorkerEvent {
    ScanStarted,
    ScanCompleted {
        displays: Vec<BatteryDisplay>,
        ready_count: usize,
        completed_at: DateTime<Local>,
    },
    CooldownSkipped {
        remaining_ms: u64,
    },
}

#[derive(Debug, Default, Clone)]
pub struct BackoffTracker {
    kb_failures: u32,
    ms_failures: u32,
}

impl BackoffTracker {
    pub fn new() -> Self {
        Self::default()
    }

    fn failures_mut(&mut self, kind: DeviceKind) -> &mut u32 {
        match kind {
            DeviceKind::CherryKeyboard => &mut self.kb_failures,
            DeviceKind::RogMouse => &mut self.ms_failures,
        }
    }

    fn failures(&self, kind: DeviceKind) -> u32 {
        match kind {
            DeviceKind::CherryKeyboard => self.kb_failures,
            DeviceKind::RogMouse => self.ms_failures,
        }
    }

    pub fn effective_interval(&self, base_secs: u32, kind: DeviceKind) -> u32 {
        if base_secs == 0 {
            return 0;
        }
        let mult = match self.failures(kind) {
            0..=1 => 1,
            2 => 2,
            _ => 4,
        };
        base_secs.saturating_mul(mult).min(MAX_BACKOFF_SECONDS)
    }

    pub fn record_outcome(&mut self, kind: DeviceKind, ready: bool) {
        let slot = self.failures_mut(kind);
        if ready {
            *slot = 0;
        } else {
            *slot = slot.saturating_add(1);
        }
    }

    pub fn reset_all(&mut self) {
        self.kb_failures = 0;
        self.ms_failures = 0;
    }
}

enum Command {
    ManualRefresh,
    SetInterval(u32),
    Shutdown,
}

pub struct PollerHandle {
    cmd_tx: Sender<Command>,
    event_rx: Mutex<Receiver<WorkerEvent>>,
    cancel: Arc<AtomicBool>,
    join: Mutex<Option<JoinHandle<()>>>,
}

impl PollerHandle {
    pub fn start(source: Arc<dyn BatterySource>, interval_seconds: u32, waker: Waker) -> Self {
        Self::start_with_cooldown(source, interval_seconds, waker, MANUAL_COOLDOWN)
    }

    pub fn start_with_cooldown(
        source: Arc<dyn BatterySource>,
        interval_seconds: u32,
        waker: Waker,
        cooldown: Duration,
    ) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (event_tx, event_rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        let cancel_worker = Arc::clone(&cancel);
        let safe_interval = sanitize_interval(interval_seconds);

        let join = thread::Builder::new()
            .name("battery-poller".into())
            .spawn(move || {
                run_worker(
                    source,
                    safe_interval,
                    cooldown,
                    waker,
                    cmd_rx,
                    event_tx,
                    cancel_worker,
                );
            })
            .expect("spawn battery-poller thread");

        Self {
            cmd_tx,
            event_rx: Mutex::new(event_rx),
            cancel,
            join: Mutex::new(Some(join)),
        }
    }

    pub fn request_refresh(&self) {
        let _ = self.cmd_tx.send(Command::ManualRefresh);
    }

    pub fn set_interval(&self, interval_seconds: u32) {
        let _ = self
            .cmd_tx
            .send(Command::SetInterval(sanitize_interval(interval_seconds)));
    }

    pub fn drain_events(&self) -> Vec<WorkerEvent> {
        let mut out = Vec::new();
        if let Ok(rx) = self.event_rx.lock() {
            while let Ok(ev) = rx.try_recv() {
                out.push(ev);
            }
        }
        out
    }

    pub fn shutdown(&self) {
        self.cancel.store(true, Ordering::SeqCst);
        let _ = self.cmd_tx.send(Command::Shutdown);
        if let Ok(mut guard) = self.join.lock()
            && let Some(handle) = guard.take()
        {
            let _ = handle.join();
        }
    }
}

impl Drop for PollerHandle {
    fn drop(&mut self) {
        self.shutdown();
    }
}

struct WorkerState {
    source: Arc<dyn BatterySource>,
    base_interval: u32,
    cooldown: Duration,
    waker: Waker,
    event_tx: Sender<WorkerEvent>,
    cancel: Arc<AtomicBool>,
    history: BatteryHistory,
    backoff: BackoffTracker,
    last_kb: Vec<BatteryReading>,
    last_ms: Vec<BatteryReading>,
    last_scan_done: Option<Instant>,
    kb_due: Option<Instant>,
    ms_due: Option<Instant>,
}

impl WorkerState {
    fn emit(&self, ev: WorkerEvent) {
        let _ = self.event_tx.send(ev);
        self.waker.wake();
    }

    fn perform_scan(&mut self, probe_kb: bool, probe_ms: bool) {
        if self.cancel.load(Ordering::Relaxed) || (!probe_kb && !probe_ms) {
            return;
        }
        self.emit(WorkerEvent::ScanStarted);

        let (kb_opt, ms_opt) = thread::scope(|scope| {
            let kb_handle = probe_kb.then(|| {
                let src = Arc::clone(&self.source);
                let c = Arc::clone(&self.cancel);
                scope.spawn(move || src.read_kind(DeviceKind::CherryKeyboard, &c))
            });
            let ms_handle = probe_ms.then(|| {
                let src = Arc::clone(&self.source);
                let c = Arc::clone(&self.cancel);
                scope.spawn(move || src.read_kind(DeviceKind::RogMouse, &c))
            });
            let kb_res = kb_handle.and_then(|h| h.join().ok());
            let ms_res = ms_handle.and_then(|h| h.join().ok());
            (kb_res, ms_res)
        });

        if self.cancel.load(Ordering::Relaxed) {
            return;
        }

        let now = Instant::now();
        if let Some(readings) = kb_opt {
            let ready = readings.iter().any(|r| r.state == BatteryState::Ready);
            self.backoff
                .record_outcome(DeviceKind::CherryKeyboard, ready);
            self.last_kb = readings;
            self.kb_due = next_due_at(
                now,
                self.backoff
                    .effective_interval(self.base_interval, DeviceKind::CherryKeyboard),
            );
        }
        if let Some(readings) = ms_opt {
            let ready = readings.iter().any(|r| r.state == BatteryState::Ready);
            self.backoff.record_outcome(DeviceKind::RogMouse, ready);
            self.last_ms = readings;
            self.ms_due = next_due_at(
                now,
                self.backoff
                    .effective_interval(self.base_interval, DeviceKind::RogMouse),
            );
        }

        let mut combined = Vec::with_capacity(self.last_kb.len() + self.last_ms.len());
        combined.extend(self.last_kb.iter().cloned());
        combined.extend(self.last_ms.iter().cloned());

        let ready_count = combined
            .iter()
            .filter(|r| r.state == BatteryState::Ready)
            .count();
        let displays = self.history.update(combined);
        let completed_at = Local::now();
        self.last_scan_done = Some(now);

        info!(
            ready_count,
            total = displays.len(),
            probe_kb,
            probe_ms,
            "battery poll completed"
        );
        self.emit(WorkerEvent::ScanCompleted {
            displays,
            ready_count,
            completed_at,
        });
    }
}

fn run_worker(
    source: Arc<dyn BatterySource>,
    base_interval: u32,
    cooldown: Duration,
    waker: Waker,
    cmd_rx: Receiver<Command>,
    event_tx: Sender<WorkerEvent>,
    cancel: Arc<AtomicBool>,
) {
    let mut state = WorkerState {
        source,
        base_interval,
        cooldown,
        waker,
        event_tx,
        cancel,
        history: BatteryHistory::new(),
        backoff: BackoffTracker::new(),
        last_kb: Vec::new(),
        last_ms: Vec::new(),
        last_scan_done: None,
        kb_due: None,
        ms_due: None,
    };

    // Initial startup scan.
    state.perform_scan(true, true);

    loop {
        if state.cancel.load(Ordering::Relaxed) {
            break;
        }
        let next_wake = match (state.kb_due, state.ms_due) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        };

        let recv = match next_wake {
            Some(at) => {
                let wait = at.saturating_duration_since(Instant::now());
                cmd_rx.recv_timeout(wait)
            }
            None => cmd_rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };

        match recv {
            Ok(Command::Shutdown) | Err(RecvTimeoutError::Disconnected) => break,
            Ok(Command::SetInterval(secs)) => {
                state.base_interval = secs;
                let now = Instant::now();
                state.kb_due = next_due_at(
                    now,
                    state
                        .backoff
                        .effective_interval(state.base_interval, DeviceKind::CherryKeyboard),
                );
                state.ms_due = next_due_at(
                    now,
                    state
                        .backoff
                        .effective_interval(state.base_interval, DeviceKind::RogMouse),
                );
                debug!(
                    base_interval = state.base_interval,
                    "updated polling interval"
                );
            }
            Ok(Command::ManualRefresh) => {
                if let Some(prev) = state.last_scan_done {
                    let elapsed = prev.elapsed();
                    if elapsed < state.cooldown {
                        let remaining_ms = (state.cooldown - elapsed).as_millis() as u64;
                        debug!(remaining_ms, "debounced manual refresh within cooldown");
                        state.emit(WorkerEvent::CooldownSkipped { remaining_ms });
                        continue;
                    }
                }
                state.backoff.reset_all();
                state.perform_scan(true, true);
            }
            Err(RecvTimeoutError::Timeout) => {
                let now = Instant::now();
                let due_kb = state.kb_due.is_some_and(|t| now >= t);
                let due_ms = state.ms_due.is_some_and(|t| now >= t);
                state.perform_scan(due_kb, due_ms);
            }
        }
    }
}

fn next_due_at(now: Instant, interval_secs: u32) -> Option<Instant> {
    if interval_secs == 0 {
        None
    } else {
        Some(now + Duration::from_secs(u64::from(interval_secs)))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::thread;
    use std::time::Instant;

    use super::*;
    use crate::protocol::{BatteryReading, BatteryState, DeviceModel, ReadingDetail};

    struct SlowCountingSource {
        delay: Duration,
        kb_calls: AtomicUsize,
        ms_calls: AtomicUsize,
    }

    impl BatterySource for SlowCountingSource {
        fn read_kind(&self, kind: DeviceKind, cancel: &AtomicBool) -> Vec<BatteryReading> {
            if cancel.load(Ordering::Relaxed) {
                return Vec::new();
            }
            if !self.delay.is_zero() {
                thread::sleep(self.delay);
            }
            match kind {
                DeviceKind::CherryKeyboard => {
                    self.kb_calls.fetch_add(1, Ordering::SeqCst);
                    vec![BatteryReading {
                        id: "kb".into(),
                        kind,
                        model: DeviceModel::CherryMx3,
                        vid: Some(0x046A),
                        pid: Some(0x00EA),
                        state: BatteryState::Ready,
                        percent: Some(88),
                        charging: Some(false),
                        detail: ReadingDetail::Ok,
                        checked_at: Local::now(),
                    }]
                }
                DeviceKind::RogMouse => {
                    self.ms_calls.fetch_add(1, Ordering::SeqCst);
                    vec![BatteryReading {
                        id: "ms".into(),
                        kind,
                        model: DeviceModel::RogModel("ROG Mouse (OMNI Receiver)"),
                        vid: Some(0x0B05),
                        pid: Some(0x1ACE),
                        state: BatteryState::Ready,
                        percent: Some(64),
                        charging: Some(false),
                        detail: ReadingDetail::Ok,
                        checked_at: Local::now(),
                    }]
                }
            }
        }
    }

    fn wait_for_completed(poller: &PollerHandle, timeout: Duration) -> Vec<WorkerEvent> {
        let deadline = Instant::now() + timeout;
        let mut collected = Vec::new();
        while Instant::now() < deadline {
            collected.extend(poller.drain_events());
            if collected
                .iter()
                .any(|e| matches!(e, WorkerEvent::ScanCompleted { .. }))
            {
                return collected;
            }
            thread::sleep(Duration::from_millis(10));
        }
        collected
    }

    #[test]
    fn backoff_scales_up_to_300s_on_consecutive_failures_and_resets_on_ready_or_manual() {
        let mut tracker = BackoffTracker::new();
        assert_eq!(tracker.effective_interval(60, DeviceKind::RogMouse), 60);
        assert_eq!(tracker.effective_interval(0, DeviceKind::RogMouse), 0);

        tracker.record_outcome(DeviceKind::RogMouse, false);
        assert_eq!(tracker.effective_interval(60, DeviceKind::RogMouse), 60);

        tracker.record_outcome(DeviceKind::RogMouse, false);
        assert_eq!(tracker.effective_interval(60, DeviceKind::RogMouse), 120);

        tracker.record_outcome(DeviceKind::RogMouse, false);
        assert_eq!(tracker.effective_interval(60, DeviceKind::RogMouse), 240);

        assert_eq!(tracker.effective_interval(120, DeviceKind::RogMouse), 300);
        assert_eq!(
            tracker.effective_interval(60, DeviceKind::CherryKeyboard),
            60
        );

        tracker.record_outcome(DeviceKind::RogMouse, true);
        assert_eq!(tracker.effective_interval(60, DeviceKind::RogMouse), 60);

        tracker.record_outcome(DeviceKind::CherryKeyboard, false);
        tracker.record_outcome(DeviceKind::CherryKeyboard, false);
        assert_eq!(
            tracker.effective_interval(60, DeviceKind::CherryKeyboard),
            120
        );
        tracker.reset_all();
        assert_eq!(
            tracker.effective_interval(60, DeviceKind::CherryKeyboard),
            60
        );
    }

    #[test]
    fn manual_refresh_within_cooldown_emits_cooldown_skipped_without_calling_source_twice() {
        let src = Arc::new(SlowCountingSource {
            delay: Duration::ZERO,
            kb_calls: AtomicUsize::new(0),
            ms_calls: AtomicUsize::new(0),
        });
        let wakes = Arc::new(AtomicUsize::new(0));
        let waker_hits = Arc::clone(&wakes);
        let waker = Waker::new(move || {
            waker_hits.fetch_add(1, Ordering::SeqCst);
        });

        let poller =
            PollerHandle::start_with_cooldown(src.clone(), 0, waker, Duration::from_secs(5));
        let first = wait_for_completed(&poller, Duration::from_secs(2));
        assert!(
            first
                .iter()
                .any(|e| matches!(e, WorkerEvent::ScanCompleted { .. }))
        );
        assert_eq!(src.kb_calls.load(Ordering::SeqCst), 1);

        poller.request_refresh();
        let deadline = Instant::now() + Duration::from_secs(1);
        let mut saw_skip = false;
        while Instant::now() < deadline {
            if poller
                .drain_events()
                .iter()
                .any(|e| matches!(e, WorkerEvent::CooldownSkipped { .. }))
            {
                saw_skip = true;
                break;
            }
            thread::sleep(Duration::from_millis(10));
        }
        assert!(saw_skip, "expected CooldownSkipped event");
        assert_eq!(src.kb_calls.load(Ordering::SeqCst), 1);
        assert_eq!(src.ms_calls.load(Ordering::SeqCst), 1);
        poller.shutdown();
    }

    #[test]
    fn poller_probes_keyboard_and_mouse_concurrently_and_wakes_ui() {
        let src = Arc::new(SlowCountingSource {
            delay: Duration::from_millis(120),
            kb_calls: AtomicUsize::new(0),
            ms_calls: AtomicUsize::new(0),
        });
        let wakes = Arc::new(AtomicUsize::new(0));
        let waker_hits = Arc::clone(&wakes);
        let waker = Waker::new(move || {
            waker_hits.fetch_add(1, Ordering::SeqCst);
        });

        let started = Instant::now();
        let poller = PollerHandle::start(src.clone(), 0, waker);
        let events = wait_for_completed(&poller, Duration::from_secs(2));
        let elapsed = started.elapsed();

        assert!(
            events
                .iter()
                .any(|e| matches!(e, WorkerEvent::ScanCompleted { ready_count: 2, .. }))
        );
        assert!(
            elapsed < Duration::from_millis(220),
            "expected concurrent probe (<220ms), took {:?}",
            elapsed
        );
        assert!(wakes.load(Ordering::SeqCst) >= 2);
        poller.shutdown();
    }
}
