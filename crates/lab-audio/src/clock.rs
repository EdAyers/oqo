//! Host clock: `mach_absolute_time` in nanoseconds. Same domain as
//! `oqo_io::Nanos` and as the host times CoreAudio hands the callback.

use mach2::mach_time::{mach_absolute_time, mach_timebase_info};
use std::sync::OnceLock;

fn timebase() -> (u64, u64) {
    static TB: OnceLock<(u64, u64)> = OnceLock::new();
    *TB.get_or_init(|| {
        let mut info = mach_timebase_info { numer: 0, denom: 0 };
        // SAFETY: plain out-pointer to a local struct.
        unsafe { mach_timebase_info(&mut info) };
        (info.numer as u64, info.denom as u64)
    })
}

/// Call once on a non-realtime thread before `now_ns` is used in a callback.
pub fn init() {
    timebase();
}

pub fn now_ns() -> u64 {
    let (n, d) = timebase();
    // SAFETY: no arguments, no preconditions.
    let t = unsafe { mach_absolute_time() };
    (t as u128 * n as u128 / d as u128) as u64
}
