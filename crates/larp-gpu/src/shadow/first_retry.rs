//! Yield the shadow table only before a first upload has been reserved.
//! The caller rechecks its observation with a fresh writer after every retry.
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard, OnceLock, TryLockError};

const MAX_RETRIES: u8 = 2;
static RETRIES: AtomicU64 = AtomicU64::new(0);
static FALLBACKS: AtomicU64 = AtomicU64::new(0);
static WAIT_US: AtomicU64 = AtomicU64::new(0);
static MAX_US: AtomicU64 = AtomicU64::new(0);

fn enabled() -> bool {
    static ENABLE: OnceLock<bool> = OnceLock::new();
    *ENABLE.get_or_init(|| std::env::var("LARP_FIRST_SEND_RETRY").as_deref() == Ok("1"))
}

pub(crate) fn line() {
    if !enabled() { return; }
    tracing::info!("first send retry cumulative: retries={} fallback={} outside_us={} max_us={}",
        RETRIES.load(Relaxed), FALLBACKS.load(Relaxed), WAIT_US.load(Relaxed), MAX_US.load(Relaxed));
}

pub(super) fn acquire<T>(queue: &Mutex<T>, retries: u8) -> Option<MutexGuard<'_, T>> {
    lock(queue, retries, enabled())
}

fn lock<T>(queue: &Mutex<T>, retries: u8, retry: bool) -> Option<MutexGuard<'_, T>> {
    if retry {
        match queue.try_lock() {
            Ok(guard) => return Some(guard),
            Err(TryLockError::Poisoned(err)) => return Some(err.into_inner()),
            Err(TryLockError::WouldBlock) if retries < MAX_RETRIES => return None,
            Err(TryLockError::WouldBlock) => { FALLBACKS.fetch_add(1, Relaxed); }
        }
    }
    Some(queue.lock().unwrap_or_else(|e| e.into_inner()))
}

// Taking the writer by value makes the unlock-before-wait order explicit.
// Never retain a queue guard across the caller's next table lookup.
pub(super) fn wait<T, W>(writer: W, queue: &Mutex<T>) {
    drop(writer);
    let start = std::time::Instant::now();
    drop(queue.lock().unwrap_or_else(|e| e.into_inner()));
    let us = start.elapsed().as_micros() as u64;
    RETRIES.fetch_add(1, Relaxed);
    WAIT_US.fetch_add(us, Relaxed);
    MAX_US.fetch_max(us, Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{mpsc, RwLock};
    use std::time::Duration;

    #[test]
    fn would_block_leaves_the_queue_untouched() {
        let q = Mutex::new(42);
        let owner = q.lock().unwrap();
        assert!(lock(&q, 0, true).is_none());
        assert!(lock(&q, MAX_RETRIES - 1, true).is_none());
        drop(owner);
        for (retry, n) in [(true, 0), (true, MAX_RETRIES), (false, 0)] {
            let g = lock(&q, n, retry).unwrap();
            assert_eq!(*g, 42);
            assert!(q.try_lock().is_err());
        }
    }

    #[test]
    fn table_can_change_before_other_upload_finishes() {
        let table = RwLock::new(0usize);
        let queue = Mutex::new(());
        let owner = queue.lock().unwrap();
        let (tx, rx) = mpsc::channel();
        std::thread::scope(|s| {
            let th = s.spawn(|| {
                let writer = table.write().unwrap();
                assert!(lock(&queue, 0, true).is_none());
                tx.send(()).unwrap();
                wait(writer, &queue);
                let current = *table.read().unwrap();
                assert!(queue.try_lock().is_ok());
                current
            });
            rx.recv_timeout(Duration::from_secs(3)).unwrap();
            let limit = std::time::Instant::now() + Duration::from_secs(3);
            let changed = loop {
                if let Ok(mut writer) = table.try_write() {
                    *writer = 1;
                    break true;
                }
                if std::time::Instant::now() >= limit { break false; }
                std::thread::yield_now();
            };
            drop(owner);
            assert!(changed);
            assert_eq!(th.join().unwrap(), 1);
        });
    }

    #[test]
    fn poisoned_mutex_uses_original_recovery() {
        let queue = Mutex::new(7);
        let _ = std::panic::catch_unwind(|| {
            let _guard = queue.lock().unwrap();
            panic!("test poison");
        });
        assert_eq!(*lock(&queue, 0, true).unwrap(), 7);
        assert_eq!(*lock(&queue, 0, false).unwrap(), 7);
    }
}
