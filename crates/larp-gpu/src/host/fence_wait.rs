//! Wait for a value already signalled on a queue. The event is only a wakeup:
//! it does not prove that the GPU has finished using the caller's resources.
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Graphics::Direct3D12::{ID3D12Device, ID3D12Fence};
use windows::Win32::System::Threading::{INFINITE, WaitForSingleObject};

use super::cardwait::{self, Mode};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Step {
    Event(u32),
    Poll,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stop {
    Removed,
    TimedOut(u64),
}

// A single deadline includes registration and all wakes. An unsuccessful
// registration must never be followed by a wait on the unarmed event.
fn follow(
    target: u64,
    armed: bool,
    mode: Mode,
    bound: Option<Duration>,
    mut elapsed: impl FnMut() -> Duration,
    mut completed: impl FnMut() -> u64,
    mut step: impl FnMut(Step) -> bool,
) -> Result<(), Stop> {
    let watchdog = mode == Mode::Watchdog;
    let limit = if watchdog { bound } else { None };
    // Probe immediately on failure. On success consume the wake first, even
    // when the signal was already complete at registration.
    let mut probe = !armed;
    let mut early_wake = false;
    loop {
        if probe {
            let value = completed();
            if value == u64::MAX {
                return Err(Stop::Removed);
            }
            if value >= target {
                return Ok(());
            }
            if limit.is_some_and(|budget| elapsed() >= budget) {
                return Err(Stop::TimedOut(value));
            }
        }
        if armed {
            let ms = if early_wake {
                1
            } else if watchdog {
                let left = limit.map_or(Duration::from_secs(1), |d| d.saturating_sub(elapsed()));
                // A zero length wait at the deadline still checks the fence below.
                left.as_nanos().div_ceil(1_000_000).min(1000) as u32
            } else if cfg!(feature = "diagnostics") && mode == Mode::Off {
                1000
            } else {
                INFINITE
            };
            // The registration is still valid after an old notification.
            // Consume the actual wake as well, or it can leak into the next wait.
            early_wake |= step(Step::Event(ms));
        } else {
            step(Step::Poll);
        }
        probe = true;
    }
}

pub(super) fn after_signal(
    device: &ID3D12Device,
    fence: &ID3D12Fence,
    target: u64,
    event: HANDLE,
    queue: usize,
    what: &'static str,
) {
    let _noted = crate::stall::doing(crate::stall::Doing::CardWait, 0);
    let start = Instant::now();
    let mode = cardwait::mode();
    // SAFETY: the caller keeps the fence and its dedicated event alive
    // and serializes its waits. Signal was successfully enqueued.
    let registration = unsafe { fence.SetEventOnCompletion(target, event) };
    // SAFETY: the live fence belongs to this device.
    let completed = || unsafe { fence.GetCompletedValue() };
    if let Err(e) = &registration {
        // Bound logging even when every submission needs the fallback.
        static FAILURES: AtomicU64 = AtomicU64::new(0);
        let count = FAILURES.fetch_add(1, Ordering::Relaxed) + 1;
        if count.is_power_of_two() {
            tracing::warn!(
                what,
                queue,
                target,
                completed = completed(),
                count,
                hr = format_args!("{:#010x}", e.code().0 as u32),
                "SetEventOnCompletion failed, polling submitted fence"
            );
        }
    }

    let mut next_check = Duration::from_secs(1);
    #[cfg(feature = "diagnostics")]
    let mut reported = false;
    let status = follow(
        target,
        registration.is_ok(),
        mode,
        cardwait::bound(),
        || start.elapsed(),
        completed,
        |step| {
            let woke = match step {
                Step::Poll => {
                    std::thread::sleep(Duration::from_millis(1));
                    false
                }
                Step::Event(ms) => {
                    // SAFETY: this is the live event registered above.
                    match unsafe { WaitForSingleObject(event, ms) } {
                        WAIT_OBJECT_0 => true,
                        WAIT_TIMEOUT => false,
                        other => super::fail(format_args!(
                            "card wait for {what} failed ({:#x})",
                            other.0
                        )),
                    }
                }
            };
            let elapsed = start.elapsed();
            if elapsed >= next_check {
                next_check += Duration::from_secs(1);
                // SAFETY: a query on the device owning this fence.
                if unsafe { device.GetDeviceRemovedReason() }.is_err() {
                    super::fail(format_args!(
                        "device removed waiting for {what}, queue {queue}, target {target}"
                    ));
                }
                #[cfg(feature = "diagnostics")]
                if !reported
                    && ((mode == Mode::Watchdog && elapsed >= Duration::from_secs(5))
                        || (mode == Mode::Off && elapsed >= Duration::from_secs(10)))
                {
                    reported = true;
                    if mode == Mode::Off {
                        tracing::warn!(what, "card wait: not ended after 10 s");
                    }
                    super::unfinished_flights();
                }
            }
            woke
        },
    );
    match status {
        Err(Stop::Removed) => super::fail(format_args!(
            "device removed waiting for {what}, queue {queue}, target {target}"
        )),
        Err(Stop::TimedOut(done)) => {
            let context = format!(
                "card wait for {what} exceeded LARP_CARD_WAIT_BOUND_S after {} s, queue {queue}, target {target}, completed {done}, registration {:?}, submissions started {}, finished {}",
                start.elapsed().as_secs(),
                registration.err().map(|e| e.code()),
                super::started(),
                super::finished()
            );
            crate::stall::say(&context);
            super::fail(format_args!("{context}"));
        }
        Ok(()) => {}
    }
    // Removal can wake every registered event. Do not read back the data
    // or recycle the allocator on a removed device.
    // SAFETY: a query on the device owning this fence.
    if unsafe { device.GetDeviceRemovedReason() }.is_err() {
        super::fail(format_args!(
            "device removed completing {what}, queue {queue}, target {target}"
        ));
    }
    if (mode != Mode::Off && start.elapsed() >= Duration::from_secs(1))
        || (cfg!(feature = "diagnostics")
            && mode == Mode::Off
            && start.elapsed() >= Duration::from_secs(10))
    {
        tracing::warn!(
            what,
            queue,
            target,
            ms = start.elapsed().as_millis() as u64,
            "card wait ended"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    const LIMIT: Duration = Duration::from_secs(30);

    #[test]
    fn registration_error_can_recover_without_a_second_submission() {
        let polls = Cell::new(0);
        let result = follow(
            9,
            false,
            Mode::Watchdog,
            Some(LIMIT),
            || Duration::from_millis(polls.get()),
            || 6 + polls.get(),
            |step| {
                assert_eq!(step, Step::Poll);
                polls.set(polls.get() + 1);
                false
            },
        );
        assert_eq!(result, Ok(()));
        assert_eq!(polls.get(), 3);
    }

    #[test]
    fn registration_error_cannot_bypass_or_restart_the_deadline() {
        for armed in [false, true] {
            let time = Cell::new(29);
            let result = follow(
                9,
                armed,
                Mode::Watchdog,
                Some(LIMIT),
                || Duration::from_secs(time.get()),
                || 8,
                |step| {
                    assert_eq!(step, if armed { Step::Event(1000) } else { Step::Poll });
                    assert_eq!(time.replace(30), 29);
                    false
                },
            );
            assert_eq!(result, Err(Stop::TimedOut(8)));
        }
    }

    #[test]
    fn an_old_wake_cannot_release_a_new_readback() {
        let steps = Cell::new(0);
        let result = follow(
            9,
            true,
            Mode::Watchdog,
            Some(LIMIT),
            || Duration::ZERO,
            || if steps.get() == 2 { 9 } else { 8 },
            |step| {
                let n = steps.get();
                assert_eq!(step, [Step::Event(1000), Step::Event(1)][n]);
                steps.set(n + 1);
                true
            },
        );
        assert_eq!(result, Ok(()));
        assert_eq!(steps.get(), 2);
    }

    #[test]
    fn one_stale_wake_cannot_force_polling_on_subsequent_targets() {
        for mode in [Mode::Watchdog, Mode::Report, Mode::Off] {
            let stale = Cell::new(true);
            let value = Cell::new(0);
            let waits = Cell::new(0);
            for target in 1..=8 {
                let result = follow(
                    target,
                    true,
                    mode,
                    Some(LIMIT),
                    || Duration::ZERO,
                    || value.get(),
                    |step| {
                        let n = waits.get();
                        waits.set(n + 1);
                        let Step::Event(ms) = step else {
                            panic!("lost a live registration")
                        };
                        if n == 1 {
                            assert_eq!(ms, 1);
                        } else {
                            assert!(ms >= 1000);
                        }
                        if !stale.replace(false) {
                            value.set(target);
                        }
                        true
                    },
                );
                assert_eq!(result, Ok(()));
                assert_eq!(value.get(), target);
            }
            assert_eq!(waits.get(), 9);
        }
    }

    #[test]
    fn removal_never_counts_as_completion() {
        for armed in [false, true] {
            let result = follow(
                9,
                armed,
                Mode::Watchdog,
                Some(LIMIT),
                || Duration::ZERO,
                || u64::MAX,
                |_| true,
            );
            assert_eq!(result, Err(Stop::Removed));
        }
    }

    #[test]
    fn completion_at_the_deadline_wins_even_if_the_wake_is_late() {
        let result = follow(
            9,
            true,
            Mode::Watchdog,
            Some(LIMIT),
            || LIMIT,
            || 9,
            |step| {
                assert_eq!(step, Step::Event(0));
                false
            },
        );
        assert_eq!(result, Ok(()));
    }

    #[test]
    fn unbounded_policies_do_not_gain_a_deadline() {
        for (mode, limit) in [
            (Mode::Off, Some(LIMIT)),
            (Mode::Report, Some(LIMIT)),
            (Mode::Watchdog, None),
        ] {
            let ready = Cell::new(false);
            let result = follow(
                9,
                false,
                mode,
                limit,
                || LIMIT * 2,
                || if ready.get() { 9 } else { 8 },
                |step| {
                    assert_eq!(step, Step::Poll);
                    assert!(!ready.replace(true));
                    false
                },
            );
            assert_eq!(result, Ok(()));
        }
    }
}
