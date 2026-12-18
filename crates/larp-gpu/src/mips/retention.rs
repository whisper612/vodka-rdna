//! Optional two-list replacement for unused mip textures. The only owner
//! of resources remains Store::by_name. All mutations run under MIPS.
use super::Name;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::OnceLock;

const HISTORY: usize = 32_768;
const WINDOW: u64 = 120;

pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var("LARP_MIP_REUSE").as_deref() == Ok("1"))
}

// Record only keys. A ticket disambiguates a second eviction of the same
// key while its earlier ticket is still in the ring.
#[derive(Default)]
pub(super) struct History {
    ring: VecDeque<(Name, u64)>,
    last: HashMap<Name, (u64, u64, bool)>,
    ticket: u64,
}

impl History {
    pub(super) fn dropped(&mut self, name: Name, frame: u64) {
        if self.ring.len() == HISTORY
            && let Some((old, id)) = self.ring.pop_front()
            && self.last.get(&old).is_some_and(|entry| entry.0 == id)
        {
            self.last.remove(&old);
        }
        self.ticket = self.ticket.wrapping_add(1);
        self.ring.push_back((name, self.ticket));
        self.last.insert(name, (self.ticket, frame, false));
    }

    // One return per eviction, even when parallel changes ask repeatedly.
    pub(super) fn miss(&mut self, name: Name, frame: u64) -> Option<u64> {
        let (_, evicted, seen) = self.last.get_mut(&name)?;
        let age = frame.checked_sub(*evicted)?;
        if *seen || age > WINDOW {
            return None;
        }
        *seen = true;
        Some(age)
    }

    pub(super) fn entered(&mut self, name: Name, frame: u64) -> bool {
        self.last.remove(&name).is_some_and(|(_, at, requested)| {
            requested && frame.checked_sub(at).is_some_and(|age| age <= WINDOW)
        })
    }
}

// Tier dominates reuse. With the upstream switches off every tier is zero.
type Key = (u8, u64);

struct Hot {
    name: Name,
    bytes: u64,
    frame: u64,
}

#[derive(Default)]
pub(super) struct Kept {
    cold: BTreeMap<Key, Name>,
    hot: BTreeMap<Key, Hot>,
    hot_bytes: u64,
}

impl Kept {
    pub(super) fn len(&self) -> usize {
        self.cold.len() + self.hot.len()
    }

    pub(super) fn iter(&self) -> impl Iterator<Item = (&Key, &Name)> {
        self.cold.iter().chain(self.hot.iter().map(|(tick, h)| (tick, &h.name)))
    }

    pub(super) fn insert(&mut self, tick: Key, name: Name, bytes: u64, frame: u64, protect: bool, limit: u64) {
        if protect && bytes > 0 && bytes <= limit / 2 {
            self.hot.insert(tick, Hot { name, bytes, frame });
            self.hot_bytes += bytes;
            self.rebalance(limit);
        } else {
            self.cold.insert(tick, name);
        }
    }

    // Demotion preserves the original recency. No resource is pinned.
    pub(super) fn rebalance(&mut self, limit: u64) {
        while self.hot_bytes > limit / 2 {
            let Some((tick, h)) = self.hot.pop_first() else { break };
            self.hot_bytes -= h.bytes;
            self.cold.insert(tick, h.name);
        }
    }

    pub(super) fn remove(&mut self, tick: &Key) -> Option<(Name, bool)> {
        if let Some(name) = self.cold.remove(tick) {
            return Some((name, false));
        }
        let h = self.hot.remove(tick)?;
        self.hot_bytes -= h.bytes;
        Some((h.name, true))
    }

    pub(super) fn pop(&mut self, frame: u64) -> Option<(Name, bool)> {
        let tick = match (self.cold.first_key_value(), self.hot.first_key_value()) {
            (Some((&c, _)), Some((&h, _))) if h.0 < c.0 => h,
            (Some((&c, _)), Some((&h, item))) if h < c && frame.saturating_sub(item.frame) >= WINDOW => h,
            (Some((&c, _)), _) => c,
            (_, Some((&h, _))) => h,
            _ => return None,
        };
        self.remove(&tick)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(index: u32) -> Name {
        Name { path: 0x1234, index, first: 3 }
    }

    #[test]
    fn exact_key_once_per_drop_until_expiry() {
        let mut h = History::default();
        h.dropped(key(3), 9);
        assert_eq!(h.miss(Name { first: 2, ..key(3) }, 10), None);
        assert_eq!(h.miss(Name { path: 42, ..key(3) }, 10), None);
        assert_eq!(h.miss(key(3), 18), Some(9));
        assert_eq!(h.miss(key(3), 19), None);
        assert!(h.entered(key(3), 20));
        assert!(!h.entered(key(3), 21));
        h.dropped(key(3), 22);
        assert_eq!(h.miss(key(3), 23 + WINDOW), None);
        assert!(!h.entered(key(3), 23 + WINDOW));
    }

    #[test]
    fn history_bound_and_old_ticket_cannot_erase_newer_drop() {
        let mut h = History::default();
        h.dropped(key(0), 0);
        h.dropped(key(0), 1);
        for i in 1..HISTORY as u32 {
            h.dropped(key(i), 2);
        }
        assert_eq!(h.miss(key(0), 3), Some(2));
        h.dropped(key(99_999), 4);
        assert_eq!(h.ring.len(), HISTORY);
        assert_eq!(h.last.len(), HISTORY);
        assert!(!h.entered(key(0), 5));
    }

    #[test]
    fn hot_survives_scan_but_can_be_reclaimed() {
        let mut q = Kept::default();
        q.insert((0, 1), key(1), 5, 1, true, 10);
        q.insert((0, 2), key(2), 4, 2, false, 10);
        assert_eq!(q.pop(3), Some((key(2), false)));
        assert_eq!(q.pop(3), Some((key(1), true)));
        assert_eq!(q.hot_bytes, 0);
        assert!(q.pop(3).is_none());
    }

    #[test]
    fn byte_limit_demotion_expiry_and_zero_budget() {
        let mut q = Kept::default();
        q.insert((0, 1), key(1), 4, 1, true, 10);
        q.insert((0, 2), key(2), 3, 2, true, 10);
        assert_eq!(q.hot_bytes, 3);
        assert_eq!(q.pop(2), Some((key(1), false)));
        q.insert((0, 3), key(3), 2, 3, false, 10);
        assert_eq!(q.pop(2 + WINDOW), Some((key(2), true)));
        q.insert((0, 4), key(4), 4, 5, true, 10);
        q.rebalance(0);
        assert_eq!(q.hot_bytes, 0);
        assert_eq!(q.pop(6), Some((key(3), false)));
        assert_eq!(q.pop(6), Some((key(4), false)));
    }

    #[test]
    fn compaction_removes_both_lists_and_disabled_order_is_fifo() {
        let mut q = Kept::default();
        for i in 1..=8 {
            q.insert((0, i), key(i as u32), 1, i, i % 2 == 0, 10);
        }
        let ticks: Vec<_> = q.iter().filter(|(_, n)| n.index <= 4).map(|(&i, _)| i).collect();
        for i in ticks {
            q.remove(&i).unwrap();
        }
        assert_eq!((q.hot_bytes, q.len()), (2, 4));
        q.rebalance(0);
        for i in 5..=8 {
            assert_eq!(q.pop(9), Some((key(i), false)));
        }
        assert_eq!(q.len(), 0);
    }

    #[test]
    fn tier_precedes_reuse_and_deadlines_can_remove_protected_entries() {
        let mut q = Kept::default();
        q.insert((super::super::TIER_SMALL, 1), key(1), 1, 0, false, 10);
        q.insert((super::super::TIER_FINE, 2), key(2), 2, 1, true, 10);
        q.insert((super::super::TIER_FINE, 3), key(3), 2, 2, false, 10);
        assert_eq!(q.pop(3), Some((key(3), false)));
        assert_eq!(q.pop(3), Some((key(2), true)));
        q.insert((super::super::TIER_FINE, 4), key(4), 2, 3, true, 10);
        assert_eq!(q.remove(&(super::super::TIER_FINE, 4)), Some((key(4), true)));
        assert_eq!(q.hot_bytes, 0);
        assert_eq!(q.pop(4), Some((key(1), false)));
        assert_eq!(q.len(), 0);
    }

    #[test]
    fn tier_order_without_protection_is_lexicographic() {
        let mut q = Kept::default();
        for (t, i) in [(2, 1), (0, 2), (1, 3), (0, 4)] {
            q.insert((t, i), key(i as u32), 3, 0, false, 10);
        }
        for i in [2, 4, 3, 1] {
            assert_eq!(q.pop(1), Some((key(i), false)));
        }
        assert!(q.pop(1).is_none());
    }
}
