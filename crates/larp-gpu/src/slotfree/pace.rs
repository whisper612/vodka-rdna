//! Soft wall-time budget for completed view slots. Protected by QUEUE.
//! At most one ordinary drainer owns it. A concurrent caller never waits
//! for a callback and can still stamp new entries or enforce LIMIT.
use super::{FRAMES, LIMIT};
use std::sync::OnceLock;

pub(super) const CHUNK: usize = 64;
const FRAME_NS: u64 = 2_000_000;
const HIGH_WATER: usize = LIMIT / 2;

pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_SLOT_PACE").as_deref() == Ok("1"))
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
    active: bool,
}

impl Budget {
    pub(super) const fn new() -> Self {
        Self { frame: 0, spent: 0, active: false }
    }

    pub(super) fn exhausted(&self) -> bool {
        self.spent >= FRAME_NS
    }

    // Only called with eligible work or the original overflow condition.
    pub(super) fn claim(&mut self, frame: u64, depth: usize, age: u64) -> Permit {
        if self.active {
            return Permit::Busy;
        }
        if frame != self.frame {
            self.frame = frame;
            self.spent = 0;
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
        self.active = more && !self.exhausted();
        self.active
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::Queue;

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
