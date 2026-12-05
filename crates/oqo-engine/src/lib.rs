//! The oqo host: runs module instances, owns params (storage, smoothing),
//! allocates voices, runs the per-voice envelope, publishes telemetry, and
//! renders offline. Implements the contract in `docs/modules.md` for the
//! voiced-instrument case (M1); the other kinds arrive with later milestones.
//!
//! Nothing here touches a platform: the audio thread calls
//! [`Engine::push_command`] / [`Engine::process`]; the control side reads
//! [`Shared`] snapshots. Both are plain protocol types from `oqo-module`.

pub mod analysis;
pub mod cell;
pub mod engine;
pub mod host_params;
pub mod params;
pub mod shared;
pub mod targets;

pub use engine::{Engine, enable_ftz, slot_seed};
pub use shared::{ModSnapshot, SeqSnapshot, Shared, Snapshot};

// Unit tests need the allocation guard, like the binaries.
#[cfg(test)]
#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;
