//! Host clock: `mach_absolute_time` in nanoseconds, the one clock for input and audio.

use oqo_io::Nanos;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};

static FALLBACKS: AtomicU64 = AtomicU64::new(0);

/// How many device timestamps were off our clock and replaced by arrival time.
pub fn fallbacks() -> u64 {
    FALLBACKS.load(Ordering::Relaxed)
}

#[repr(C)]
struct TimebaseInfo {
    numer: u32,
    denom: u32,
}

unsafe extern "C" {
    fn mach_absolute_time() -> u64;
    fn mach_timebase_info(info: *mut TimebaseInfo) -> i32;
}

fn timebase() -> (u64, u64) {
    static TB: OnceLock<(u64, u64)> = OnceLock::new();
    *TB.get_or_init(|| {
        let mut i = TimebaseInfo { numer: 0, denom: 0 };
        // SAFETY: valid pointer to a properly sized struct.
        unsafe { mach_timebase_info(&mut i) };
        (i.numer.max(1) as u64, i.denom.max(1) as u64)
    })
}

pub fn ticks_to_ns(ticks: u64) -> u64 {
    let (n, d) = timebase();
    (ticks as u128 * n as u128 / d as u128) as u64
}

pub fn now() -> Nanos {
    // SAFETY: no preconditions.
    Nanos(ticks_to_ns(unsafe { mach_absolute_time() }))
}

/// Use a device-reported timestamp only if it is on our clock (within 1 s of
/// now); otherwise fall back to the callback's arrival time.
pub fn on_host_clock(device_ns: u64) -> Nanos {
    let now = now();
    if device_ns.abs_diff(now.0) < 1_000_000_000 {
        Nanos(device_ns)
    } else {
        FALLBACKS.fetch_add(1, Ordering::Relaxed);
        now
    }
}
