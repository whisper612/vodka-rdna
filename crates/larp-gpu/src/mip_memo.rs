//! Preserve CPU buffer lookups only across synthetic mip publications.
//! Descriptor records continue to use the full change history.
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};

static LAST_OTHER: AtomicU64 = AtomicU64::new(0);

/// CHANGES serializes writers. Publish the invalidating sequence before
/// the public counter advances. A newer write can only force a cache miss.
pub(crate) fn publishing(next: u64, synthetic: bool) {
    if !synthetic {
        LAST_OTHER.store(next, SeqCst);
    }
}

fn reusable(old: u64, now: u64, last_other: u64) -> bool {
    old < now && last_other <= old
}

#[inline]
pub(crate) fn only_mips(old: u64, now: u64) -> bool {
    crate::perf_profile::SETTINGS.mip_buffer_memo && reusable(old, now, LAST_OTHER.load(SeqCst))
}

#[inline]
pub(crate) fn buffer_range(addr: u64, len: u64) -> bool {
    addr.checked_add(len.max(1))
        .is_some_and(|end| end <= crate::mips::HANDLE)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_run_of_synthetic_changes_can_be_reused() {
        assert!(reusable(7, 8, 7));
        assert!(reusable(7, 12, 3));
        assert!(!reusable(7, 12, 8)); // ordinary, then synthetic
        assert!(!reusable(7, 12, 12)); // last change ordinary
        assert!(!reusable(7, 12, 13)); // concurrently publishing a later invalidation
        assert!(!reusable(7, 7, 0));
        assert!(!reusable(u64::MAX, 0, 0));
    }
    #[test]
    fn spans_must_not_reach_a_handle_or_wrap() {
        let h = crate::mips::HANDLE;
        assert!(buffer_range(h - 4, 4));
        assert!(!buffer_range(h - 4, 5));
        assert!(!buffer_range(h, 0));
        assert!(!buffer_range(u64::MAX - 1, 4));
    }
}
