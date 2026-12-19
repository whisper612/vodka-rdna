//! Startup-only pipeline concurrency. Adapted from skuza-oss/vodka
//! d3491718bee656797b8a22683a607691dad20c64 (warm worker policy).
//! The RDNA fork also overlaps CPU preparation with bounded driver calls.

use std::sync::atomic::{AtomicUsize, Ordering};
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
    if !super::startup_active() || pool.ceiling() == pool.held {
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

fn warm_finished() -> bool {
    super::AT_PHASES.load(Ordering::Relaxed) || MISSES.load(Ordering::Relaxed) > MAX_MISSES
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
pub(in crate::pipeline) fn driver_slot(cached: bool) -> Option<Permit<'static>> {
    let limit = LIMIT.get()?;
    if !super::startup_active() && HELPERS.load(Ordering::Acquire) == 0 {
        return None;
    }
    if !cached && MISSES.fetch_add(1, Ordering::Relaxed) == MAX_MISSES {
        // Pair with next's predicate under QUEUE to avoid a lost retirement wake.
        let _queue = super::QUEUE.lock().unwrap_or_else(|e| e.into_inner());
        super::AVAILABLE.notify_all();
    }
    limit.enter(cached)
}

struct DriverLimit {
    amd: bool,
    free: Mutex<usize>,
    room: Condvar,
}

impl DriverLimit {
    fn new(count: usize, amd: bool) -> Self {
        Self {
            amd,
            free: Mutex::new(count),
            room: Condvar::new(),
        }
    }

    fn enter(&self, cached: bool) -> Option<Permit<'_>> {
        if cached && !self.amd {
            return None;
        }
        let free = self.free.lock().unwrap_or_else(|e| e.into_inner());
        let mut free = self
            .room
            .wait_while(free, |n| *n == 0)
            .unwrap_or_else(|e| e.into_inner());
        *free -= 1;
        Some(Permit(self))
    }
}

pub(in crate::pipeline) struct Permit<'a>(&'a DriverLimit);

impl Drop for Permit<'_> {
    fn drop(&mut self) {
        *self.0.free.lock().unwrap_or_else(|e| e.into_inner()) += 1;
        self.0.room.notify_one();
    }
}
