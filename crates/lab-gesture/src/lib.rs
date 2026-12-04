//! Gesture lab: keys play a synth, the trackpad drives its params, five
//! candidate mappings behind the number keys. Throwaway prototype; the edges
//! (`edge`, `live`) and the pure `session`/`mapping`/`ui` are written to be lifted.

pub mod demo;
pub mod edge;
pub mod engine;
pub mod frames;
pub mod live;
pub mod mapping;
pub mod replay;
pub mod session;
pub mod synth;
pub mod ui;

// Unit tests need the allocation-guard allocator, like the binary (main.rs).
#[cfg(test)]
#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;
