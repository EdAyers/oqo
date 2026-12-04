//! lab-audio as a lib: the pieces other labs reuse (host clock, HAL queries,
//! offline helpers). The binary in `main.rs` is the spike CLI.

#![allow(dead_code)] // throwaway lab: probe fields kept for ad-hoc inspection

pub mod clock;
pub mod device;
pub mod engine;
pub mod live;
pub mod offline;
pub mod report;
pub mod synth;

// Unit tests here need the allocation-guard allocator, like the binary's (main.rs).
#[cfg(test)]
#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;
