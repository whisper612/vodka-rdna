//! Soft wall-time budget for completed view slots. Protected by QUEUE.
//! At most one ordinary drainer owns it. A concurrent caller never waits
//! for a callback and can still stamp new entries or enforce LIMIT.
use super::{FRAMES, LIMIT, Queue};
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub(super) const CHUNK: usize = 64;
const FRAME_NS: u64 = 2_000_000;
// Allow one more budget if submissions continue during a long load/stall.
// This never advances the frame used to stamp entries or test their age.
const STALLED: Duration = Duration::from_millis(50);
const HIGH_WATER: usize = LIMIT / 2;

pub(super) fn enabled() -> bool {
    crate::perf_profile::SETTINGS.slot_pace
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Permit {
    Unlimited,
    Normal,
    CatchUp,
    Busy,
}

impl Permit {
    pub(super) fn owns_budget(self) -> bool {
        matches!(self, Self::Normal | Self::CatchUp)
    }

    pub(super) fn limit(self) -> usize {
        match self {
            Self::Unlimited => usize::MAX,
            Self::Normal | Self::CatchUp => CHUNK,
            Self::Busy => 0,
        }
    }
}

pub(super) struct Budget {
    frame: u64,
    spent: u64,
    exhausted_at: Option<Instant>,
    active: bool,
}

impl Budget {
    pub(super) const fn new() -> Self {
        Self { frame: 0, spent: 0, exhausted_at: None, active: false }
    }

    pub(super) fn exhausted(&self) -> bool {
        self.spent >= FRAME_NS
    }

    // Only called with eligible work or the original overflow condition.
    pub(super) fn claim(&mut self, frame: u64, depth: usize, age: u64) -> Permit {
        if self.active {
            return Permit::Busy;
        }
        if frame != self.frame || self.exhausted_at.is_some_and(|at| at.elapsed() >= STALLED) {
            self.frame = frame;
            self.spent = 0;
            self.exhausted_at = None;
        }
        let permit = if !self.exhausted() {
            Permit::Normal
        } else if depth >= HIGH_WATER || age >= FRAMES + 2 {
            Permit::CatchUp
        } else {
            return Permit::Busy;
        };
        self.active = true;
        permit
    }

    pub(super) fn charge(&mut self, cost_ns: u64, more: bool) -> bool {
        debug_assert!(self.active);
        self.spent = self.spent.saturating_add(cost_ns);
        if self.exhausted() {
            // Catch-up chunks must not keep pushing the deadline back.
            self.exhausted_at.get_or_insert_with(Instant::now);
        }
        self.active = more && !self.exhausted();
        self.active
    }
}

/// Declare before taking the queue lock. During unwinding the queue guard
/// must drop first. A reentrant or overflow-only drain never owns this claim.
pub(super) struct DrainGuard<'a> {
    queue: &'a Mutex<Queue>,
    armed: bool,
}

impl<'a> DrainGuard<'a> {
    pub(super) fn new(queue: &'a Mutex<Queue>) -> Self {
        Self { queue, armed: false }
    }

    pub(super) fn claim(&mut self, budget: &mut Budget, frame: u64, depth: usize, age: u64) -> Permit {
        let permit = budget.claim(frame, depth, age);
        self.armed = permit.owns_budget();
        permit
    }

    pub(super) fn charge(&mut self, budget: &mut Budget, cost_ns: u64, more: bool) -> bool {
        self.armed = budget.charge(cost_ns, more);
        self.armed
    }
}

impl Drop for DrainGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            self.queue.lock().unwrap_or_else(|e| e.into_inner()).pace.active = false;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stalled_frame_can_retry_only_ready_slots_and_never_steals_a_claim() {
        let mut q = Queue::new();
        q.push(1, 7);
        q.push(2, 8);
        q.push(3, 10);
        q.stamp(10, 42);
        q.stamp(11, 43);
        assert_eq!(q.pace.claim(11, 3, 4), Permit::Normal);
        assert!(!q.pace.charge(FRAME_NS, false));
        // Simulate a long pause without sleeping or advancing frame 11.
        q.pace.exhausted_at = Some(Instant::now() - STALLED);
        assert_eq!(q.pace.claim(11, 3, 4), Permit::Normal);
        assert_eq!(q.pace.claim(11, LIMIT, 20), Permit::Busy);
        assert_eq!(q.take_stamped(11, 42, CHUNK), (vec![1], 0, 4));
        assert_eq!(q.stamped, 1);
        assert_eq!(q.entries[0].stamp, 43);
        assert_eq!(q.entries[1].stamp, 0);
        assert!(!q.pace.charge(FRAME_NS, false));
        assert!(q.pace.exhausted());
    }

    #[test]
    fn callback_unwind_releases_only_the_owning_drain() {
        let queue = Mutex::new(Queue::new());
        let result = std::panic::catch_unwind(|| {
            let mut owner = DrainGuard::new(&queue);
            let mut q = queue.lock().unwrap();
            assert_eq!(owner.claim(&mut q.pace, 10, 100, FRAMES), Permit::Normal);
            assert!(owner.charge(&mut q.pace, 1, true));
            drop(q);
            // Re-entry during the second callback must not disarm the outer drain.
            let mut nested = DrainGuard::new(&queue);
            assert_eq!(nested.claim(&mut queue.lock().unwrap().pace, 11, LIMIT, 10), Permit::Busy);
            drop(nested);
            assert!(queue.lock().unwrap().pace.active);
            panic!("simulated callback failure");
        });
        let err = result.unwrap_err();
        assert_eq!(err.downcast_ref::<&str>(), Some(&"simulated callback failure"));
        let mut q = queue.lock().unwrap();
        assert_eq!(q.pace.spent, 1);
        assert_eq!(q.pace.claim(10, 99, FRAMES), Permit::Normal);
    }

    #[test]
    fn both_callers_share_the_clock_and_never_steal_an_active_drain() {
        let mut b = Budget::new();
        assert_eq!(b.claim(50, 200, FRAMES), Permit::Normal);
        assert!(b.charge(FRAME_NS / 2, true));
        assert_eq!(b.claim(51, LIMIT, 20), Permit::Busy);
        assert!(!b.charge(1, false));
        assert_eq!(b.claim(50, 200, FRAMES), Permit::Normal);
        assert!(!b.charge(FRAME_NS / 2, true));
        assert_eq!(b.claim(50, 200, FRAMES), Permit::Busy);
        assert_eq!(b.claim(50, 200, FRAMES + 2), Permit::CatchUp);
        assert!(!b.charge(1, false));
        assert_eq!(b.claim(50, HIGH_WATER, FRAMES), Permit::CatchUp);
        assert!(!b.charge(1, false));
        assert_eq!(b.claim(51, 200, FRAMES), Permit::Normal);
    }

    #[test]
    fn partial_returns_keep_the_original_stamps_and_fifo() {
        let mut q = Queue::new();
        for i in 0..150 { q.push(i, 1); }
        q.push(150, 2);
        q.stamp(4, 8);
        assert!(!q.eligible(7));
        assert!(q.take_stamped(4, 7, CHUNK).0.is_empty());
        assert_eq!(q.take_stamped(4, 8, CHUNK).0, (0..64).collect::<Vec<_>>());
        assert_eq!(q.stamped, 86);
        q.stamp(5, 15);
        assert!(q.take_stamped(5, 8, 0).0.is_empty());
        assert_eq!(q.take_stamped(5, 8, CHUNK).0, (64..128).collect::<Vec<_>>());
        assert_eq!(q.take_stamped(5, 8, CHUNK).0, (128..150).collect::<Vec<_>>());
        assert_eq!(q.stamped, 1);
        assert!(!q.eligible(14));
        assert_eq!(q.take_stamped(6, 15, CHUNK), (vec![150], 0, 4));
        assert_eq!(q.stamped, 0);
        assert!(q.entries.is_empty());
    }

    #[test]
    fn busy_overflow_removes_only_the_excess() {
        let mut q = Queue::new();
        for i in 0..=LIMIT { q.push(i as u64, 10); }
        q.stamp(13, 9);
        assert_eq!(q.take_stamped(13, 8, Permit::Busy.limit()), (vec![0], 1, 3));
        assert_eq!(q.stamped, LIMIT);
        q.push(99_999, 13);
        assert_eq!(q.take_stamped(13, 9, Permit::Busy.limit()), (vec![1], 0, 3));
        assert_eq!(q.entries.len(), LIMIT);
        assert_eq!(q.stamped, LIMIT - 1);
    }
}
