//! Cancellation and the single foreground input lease.
//!
//! Stop handling is local and independent of inference: `StopSwitch::stop_all`
//! bumps a global epoch with one atomic store, so every token captured before
//! the stop reports cancelled on its next check (target: well under 250 ms).

use parking_lot::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;

#[derive(Debug, Default)]
pub struct StopSwitch {
    epoch: AtomicU64,
}

impl StopSwitch {
    pub fn new() -> Arc<Self> {
        Arc::new(StopSwitch { epoch: AtomicU64::new(0) })
    }
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }
    /// Cancel everything captured so far. Returns the new epoch.
    pub fn stop_all(&self) -> u64 {
        self.epoch.fetch_add(1, Ordering::SeqCst) + 1
    }
}

#[derive(Debug, Clone)]
pub struct CancelToken {
    own: Arc<AtomicBool>,
    switch: Arc<StopSwitch>,
    epoch_at_start: u64,
}

impl CancelToken {
    pub fn new(switch: Arc<StopSwitch>) -> Self {
        let epoch_at_start = switch.epoch();
        CancelToken { own: Arc::new(AtomicBool::new(false)), switch, epoch_at_start }
    }
    /// A token not tied to the global stop (callers that already checked it).
    pub fn detached() -> Self {
        Self::new(StopSwitch::new())
    }
    pub fn cancel(&self) {
        self.own.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.own.load(Ordering::SeqCst) || self.switch.epoch() != self.epoch_at_start
    }
}

/// Exactly one task may own desktop input at a time. Watchers and background
/// reads never take the lease, so they can never click, type or take focus.
#[derive(Debug, Default)]
pub struct ForegroundLease {
    holder: Mutex<Option<String>>,
    /// The user's own requests waiting for their turn.
    waiting: std::sync::atomic::AtomicUsize,
}

thread_local! {
    static BACKGROUND: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static ASKED_AT: std::cell::Cell<Option<u64>> = const { std::cell::Cell::new(None) };
}

/// Remember the stop epoch at the moment a request arrived on this thread,
/// so a Stop pressed while it was still being understood counts too.
pub fn request_arrived(s: &StopSwitch) {
    ASKED_AT.with(|a| a.set(Some(s.epoch())));
}

pub fn epoch_when_asked(s: &StopSwitch) -> u64 {
    ASKED_AT.with(|a| a.get()).unwrap_or_else(|| s.epoch())
}

/// Run scheduled work: its steps let the user's requests go first.
pub fn background<T>(f: impl FnOnce() -> T) -> T {
    BACKGROUND.with(|b| b.set(true));
    let r = f();
    BACKGROUND.with(|b| b.set(false));
    r
}

pub fn in_background() -> bool {
    BACKGROUND.with(|b| b.get())
}

pub struct InLine<'a>(Option<&'a ForegroundLease>);

impl Drop for InLine<'_> {
    fn drop(&mut self) {
        if let Some(l) = self.0 {
            l.waiting.fetch_sub(1, Ordering::SeqCst);
        }
    }
}

pub struct LeaseGuard<'a> {
    lease: &'a ForegroundLease,
}

impl ForegroundLease {
    pub fn wait_in_line(&self, background: bool) -> InLine<'_> {
        if background {
            return InLine(None);
        }
        self.waiting.fetch_add(1, Ordering::SeqCst);
        InLine(Some(self))
    }
    /// Background work steps back while a request of the user waits.
    pub fn try_acquire_as(&self, task_id: &str, background: bool) -> Option<LeaseGuard<'_>> {
        if background && self.waiting.load(Ordering::SeqCst) > 0 {
            return None;
        }
        self.try_acquire(task_id)
    }
    pub fn try_acquire(&self, task_id: &str) -> Option<LeaseGuard<'_>> {
        let mut h = self.holder.lock();
        if h.is_some() {
            return None;
        }
        *h = Some(task_id.to_string());
        Some(LeaseGuard { lease: self })
    }
    pub fn holder(&self) -> Option<String> {
        self.holder.lock().clone()
    }
}

impl Drop for LeaseGuard<'_> {
    fn drop(&mut self) {
        *self.lease.holder.lock() = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn global_stop_cancels_existing_tokens_only() {
        let sw = StopSwitch::new();
        let a = CancelToken::new(sw.clone());
        assert!(!a.is_cancelled());
        let t0 = Instant::now();
        sw.stop_all();
        assert!(a.is_cancelled());
        assert!(t0.elapsed().as_millis() < 250);
        let b = CancelToken::new(sw.clone());
        assert!(!b.is_cancelled(), "a task started after the stop is not pre-cancelled");
    }

    #[test]
    fn task_cancel_is_independent() {
        let sw = StopSwitch::new();
        let a = CancelToken::new(sw.clone());
        let b = CancelToken::new(sw.clone());
        a.cancel();
        assert!(a.is_cancelled());
        assert!(!b.is_cancelled());
    }

    #[test]
    fn the_users_request_goes_before_background_work() {
        let l = ForegroundLease::default();
        let line = l.wait_in_line(false);
        assert!(l.try_acquire_as("scheduled", true).is_none(), "someone is waiting");
        let g = l.try_acquire_as("asked", false).unwrap();
        drop(line);
        assert!(l.try_acquire_as("scheduled", true).is_none(), "still one owner at a time");
        drop(g);
        assert!(l.try_acquire_as("scheduled", true).is_some());
        assert!(background(in_background) && !in_background());
    }

    #[test]
    fn single_foreground_lease() {
        let l = ForegroundLease::default();
        let g = l.try_acquire("task_a").unwrap();
        assert!(l.try_acquire("task_b").is_none());
        assert_eq!(l.holder().as_deref(), Some("task_a"));
        drop(g);
        assert!(l.try_acquire("task_b").is_some());
    }
}
