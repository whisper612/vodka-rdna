//! Startup-only pipeline concurrency. Adapted from skuza-oss/vodka
//! d3491718bee656797b8a22683a607691dad20c64 (warm worker policy).
//! The RDNA fork also overlaps CPU preparation with bounded driver calls.

use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, OnceLock};

const MIB: u64 = 1 << 20;
const RESERVE: u64 = 3072 * MIB;
const EXTRA_BYTES: u64 = 512 * MIB;
const MAX_MISSES: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Pool {
    pub steady: usize,
    pub held: usize,
    pub logical: usize,
    pub automatic: bool,
    pub amd: bool,
    pub smooth: bool,
}

impl Pool {
    fn ceiling(self) -> usize {
        if self.automatic {
            self.logical.min(24).max(self.held)
        } else {
            self.held
        }
    }

    fn target(self, warm: bool, memory: Option<(u64, u64)>) -> usize {
        let Some((commit, physical)) = memory else {
            return self.held;
        };
        // Budget for full-speed uncached creation in the original pool.
        // On RDNA even cached creates remain under that same ceiling.
        let available = commit.min(physical).saturating_sub(RESERVE);
        let budget = |per_worker| {
            let spare = available.saturating_sub(self.held as u64 * per_worker);
            (self.held + (spare / EXTRA_BYTES) as usize).min(self.ceiling())
        };
        // Cold helpers can stage at most one extra description per compiler.
        // They do not increase the number of simultaneous driver compiles.
        let cold = if self.smooth {
            budget(768 * MIB).min(self.held * 2)
        } else {
            self.held
        };
        if warm && !self.amd {
            budget(1536 * MIB)
        } else {
            cold
        }
    }
}

// Pool creation and reading the startup manifest can finish in either order.
// Coordinate once, without starting threads under either the job or launch lock.
#[derive(Default)]
struct Launch {
    pool: Option<Pool>,
    warm: Option<bool>,
    started: bool,
}

impl Launch {
    fn ready(&mut self) -> Option<(Pool, bool)> {
        if self.started {
            return None;
        }
        let pair = (self.pool?, self.warm?);
        self.started = true;
        Some(pair)
    }
}

static LAUNCH: Mutex<Launch> = Mutex::new(Launch {
    pool: None,
    warm: None,
    started: false,
});
static MISSES: AtomicUsize = AtomicUsize::new(0);
static LIMIT: OnceLock<DriverLimit> = OnceLock::new();
static HELPERS: AtomicUsize = AtomicUsize::new(0);

pub(super) fn manifest_ready(warm: bool) {
    ready(|launch| launch.warm = Some(warm));
}

pub(super) fn pool_ready(pool: Pool) {
    ready(|launch| launch.pool = Some(pool));
}

fn ready(update: impl FnOnce(&mut Launch)) {
    let pair = {
        let mut launch = LAUNCH.lock().unwrap_or_else(|e| e.into_inner());
        update(&mut launch);
        launch.ready()
    };
    let Some((pool, warm)) = pair else { return };
    if !super::startup_active() || FENCE.reached() || pool.ceiling() == pool.held {
        return;
    }
    let warm_manifest = warm;
    let warm = warm_manifest && !pool.amd && !warm_finished();
    let memory = super::avail_memory_headroom();
    let target = pool.target(warm, memory);
    let mut started = pool.held;
    for i in pool.held..target {
        let role = if warm { Role::Warm } else { Role::Prepare };
        if role.retire() || !super::startup_active() || !super::spawn_worker(i, pool.steady, role) {
            break;
        }
        started += 1;
    }
    tracing::info!(
        compilers = pool.held, workers = started, warm_manifest, warm, amd = pool.amd,
        avail_mib = ?memory.map(|(commit, physical)| commit.min(physical) >> 20),
        "host pipeline workers: startup preparation"
    );
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Role {
    Base,
    Prepare,
    Warm,
}

impl Role {
    pub(super) fn retire(self) -> bool {
        self == Self::Warm && warm_finished()
    }

    pub(super) fn enter(self) -> Helper {
        if self != Self::Base {
            HELPERS.fetch_add(1, Ordering::AcqRel);
        }
        Helper(self)
    }
}

pub(super) struct Helper(Role);

impl Drop for Helper {
    fn drop(&mut self) {
        if self.0 != Role::Base {
            HELPERS.fetch_sub(1, Ordering::AcqRel);
        }
    }
}

// AT_PHASES can be set and cleared before a sleeping worker wakes,
// particularly on an empty queue. The startup fence is one-way.
#[derive(Default)]
struct StartupFence(AtomicBool);

impl StartupFence {
    fn reach(&self) {
        self.0.store(true, Ordering::Release);
    }

    fn reached(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

static FENCE: StartupFence = StartupFence(AtomicBool::new(false));

pub(super) fn reach_render_fence() {
    FENCE.reach();
}

fn end_warm(reached: bool, misses: usize) -> bool {
    reached || misses > MAX_MISSES
}

fn warm_finished() -> bool {
    end_warm(FENCE.reached(), MISSES.load(Ordering::Relaxed))
}

// Install before any worker starts, not when the manifest arrives. A base
// worker can already be in the driver when additional workers come online.
pub(super) fn install(pool: Pool) {
    if pool.ceiling() > pool.held && (pool.smooth || !pool.amd) {
        let _ = LIMIT.set(DriverLimit::new(pool.held, pool.amd));
    }
}

// Keep the permit entirely inside one call, including on an error or SEH
// refusal. In particular a rejected blob releases it before the uncached retry.
pub(in crate::pipeline) fn driver_slot(cached: bool, worker: bool) -> Option<Permit<'static>> {
    let limit = LIMIT.get()?;
    if !super::startup_active() && HELPERS.load(Ordering::Acquire) == 0 {
        return None;
    }
    if !cached && MISSES.fetch_add(1, Ordering::Relaxed) == MAX_MISSES {
        // Pair with next's predicate under QUEUE to avoid a lost retirement wake.
        let _queue = super::QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        super::AVAILABLE.notify_all();
    }
    limit.enter(cached, worker)
}

struct Capacity {
    free: usize,
    urgent: usize,
}

struct DriverLimit {
    amd: bool,
    slots: Mutex<Capacity>,
    room: Condvar,
}

impl DriverLimit {
    fn new(count: usize, amd: bool) -> Self {
        Self {
            amd,
            slots: Mutex::new(Capacity {
                free: count,
                urgent: 0,
            }),
            room: Condvar::new(),
        }
    }

    fn enter(&self, cached: bool, worker: bool) -> Option<Permit<'_>> {
        if !self.amd && (cached || !worker) {
            return None;
        }
        // Synchronous requests (make_here) get the next available slot,
        // even with a backlog of workers preparing speculative pipelines.
        let mut slots = self.slots.lock().unwrap_or_else(|e| e.into_inner());
        if !worker {
            slots.urgent += 1;
        }
        while slots.free == 0 || (worker && slots.urgent != 0) {
            slots = self.room.wait(slots).unwrap_or_else(|e| e.into_inner());
        }
        if !worker {
            slots.urgent -= 1;
        }
        slots.free -= 1;
        Some(Permit(self))
    }
}

pub(in crate::pipeline) struct Permit<'a>(&'a DriverLimit);

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        let mut slots = self.0.slots.lock().unwrap_or_else(|e| e.into_inner());
        slots.free += 1;
        if slots.urgent != 0 {
            self.0.room.notify_all();
        } else {
            self.0.room.notify_one();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{sync::Barrier, thread};

    const GIB: u64 = 1 << 30;
    const RDNA: Pool = Pool {
        steady: 6,
        held: 8,
        logical: 16,
        automatic: true,
        amd: true,
        smooth: true,
    };
    const OTHER: Pool = Pool {
        amd: false,
        smooth: false,
        ..RDNA
    };

    #[test]
    fn startup_never_expands_a_manual_pool_or_guesses_memory() {
        for pool in [RDNA, OTHER] {
            for warm in [false, true] {
                assert_eq!(pool.target(warm, None), 8);
                assert_eq!(pool.target(warm, Some((2 * GIB, 60 * GIB))), 8);
                assert_eq!(pool.target(warm, Some((60 * GIB, 2 * GIB))), 8);
                let explicit = Pool {
                    automatic: false,
                    ..pool
                };
                assert_eq!(explicit.target(warm, Some((60 * GIB, 60 * GIB))), 8);
            }
        }
    }

    #[test]
    fn cold_prep_uses_spare_memory_and_respects_cpu_and_driver_limits() {
        let lots = Some((32 * GIB, 40 * GIB));
        let base = Pool {
            smooth: false,
            ..RDNA
        };
        assert_eq!(base.target(false, lots), 8);
        assert_eq!(base.target(true, lots), 8);
        assert_eq!(RDNA.target(false, Some((12 * GIB, 10 * GIB))), 10);
        assert_eq!(RDNA.target(false, Some((13 * GIB, 18 * GIB))), 16);
        assert_eq!(RDNA.target(true, lots), 16);
        assert_eq!(
            Pool {
                logical: 12,
                ..RDNA
            }
            .target(false, lots),
            12
        );
        assert_eq!(
            Pool {
                logical: 64,
                ..RDNA
            }
            .target(false, lots),
            16
        );
        assert_eq!(
            Pool {
                held: 4,
                steady: 4,
                ..RDNA
            }
            .target(false, lots),
            8
        );
    }

    #[test]
    fn warm_pool_retains_compiler_headroom_and_stops_on_a_cold_cache() {
        let lots = Some((40 * GIB, 40 * GIB));
        assert_eq!(OTHER.target(false, lots), 8);
        assert_eq!(OTHER.target(true, Some((17 * GIB, 30 * GIB))), 12);
        assert_eq!(
            Pool {
                logical: 64,
                ..OTHER
            }
            .target(true, lots),
            24
        );
        assert!(!end_warm(false, 8));
        assert!(end_warm(false, 9));
        assert!(end_warm(true, 0));
    }

    #[test]
    fn an_empty_render_fence_is_still_seen_after_the_wait_ends() {
        let fence = StartupFence::default();
        assert!(!end_warm(fence.reached(), 0));
        fence.reach();
        // Both a late pool and a sleeping worker see the completed fence.
        assert!(fence.reached());
        assert!(end_warm(fence.reached(), 0));
    }

    #[test]
    fn pool_and_manifest_rendezvous_once_in_either_order() {
        for warm in [false, true] {
            for manifest_first in [false, true] {
                let mut launch = Launch::default();
                if manifest_first {
                    launch.warm = Some(warm);
                } else {
                    launch.pool = Some(RDNA);
                }
                assert_eq!(launch.ready(), None);
                launch.warm = Some(warm);
                launch.pool = Some(RDNA);
                assert_eq!(launch.ready(), Some((RDNA, warm)));
                assert_eq!(launch.ready(), None);
            }
        }
    }

    #[test]
    fn amd_loads_and_uncached_retries_share_one_driver_budget() {
        let gate = DriverLimit::new(RDNA.held, RDNA.amd);
        let workers = RDNA.target(false, Some((20 * GIB, 20 * GIB)));
        let prepared = Barrier::new(workers);
        let active = AtomicUsize::new(0);
        let peak = AtomicUsize::new(0);
        let calls = AtomicUsize::new(0);
        thread::scope(|scope| {
            for id in 0..workers {
                let (gate, prepared, active, peak, calls) =
                    (&gate, &prepared, &active, &peak, &calls);
                scope.spawn(move || {
                    // CPU preparation can run for every job before taking a slot.
                    prepared.wait();
                    for pass in 0..=id % 2 {
                        let cached = id % 2 == 1 && pass == 0;
                        let _permit = gate
                            .enter(cached, true)
                            .expect("AMD also limits cached loads");
                        let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                        peak.fetch_max(now, Ordering::SeqCst);
                        calls.fetch_add(1, Ordering::SeqCst);
                        thread::sleep(std::time::Duration::from_millis(2));
                        active.fetch_sub(1, Ordering::SeqCst);
                    }
                });
            }
        });
        let max = peak.load(Ordering::SeqCst);
        assert!((1..=RDNA.held).contains(&max));
        assert_eq!(gate.slots.lock().unwrap().free, RDNA.held);
        assert_eq!(calls.load(Ordering::SeqCst), workers + workers / 2);
        println!(
            "preparation={workers} driver_peak={max} jobs_with_retry={}",
            workers / 2
        );
    }

    #[test]
    fn synchronous_request_takes_the_next_available_amd_slot() {
        let gate = DriverLimit::new(1, true);
        let (tx, rx) = std::sync::mpsc::channel();
        thread::scope(|scope| {
            let held = gate.enter(false, true).unwrap();
            let bg = tx.clone();
            let shared = &gate;
            scope.spawn(move || {
                let _p = shared.enter(false, true).unwrap();
                bg.send("worker").unwrap();
            });
            scope.spawn(move || {
                let _p = shared.enter(true, false).unwrap();
                tx.send("urgent").unwrap();
            });
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while gate.slots.lock().unwrap().urgent == 0 {
                assert!(std::time::Instant::now() < deadline);
                thread::yield_now();
            }
            drop(held);
        });
        assert_eq!(rx.recv().unwrap(), "urgent");
        assert_eq!(rx.recv().unwrap(), "worker");
    }

    #[test]
    fn non_amd_cache_loads_and_title_calls_keep_their_previous_path() {
        let gate = DriverLimit::new(1, false);
        assert!(gate.enter(true, true).is_none());
        assert!(gate.enter(false, false).is_none());
        let attempt = || -> Result<(), ()> {
            let _slot = gate.enter(false, true).unwrap();
            assert_eq!(gate.slots.lock().unwrap().free, 0);
            Err(())
        };
        assert_eq!(attempt(), Err(()));
        assert_eq!(gate.slots.lock().unwrap().free, 1);
    }
}
