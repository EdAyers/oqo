//! The modulator template: `just new-module <name> --kind modulator` copies this
//! crate to `crates/oqo-mod-<name>` and registers it. It is a real, compiling
//! modulator (a free-running wobble: four shapes, RATE in Hz, click = restart) that the
//! harness tests on every `just check`.
//!
//! Files, in the order you edit them:
//! - `desc.rs`      : the static declaration: params, pages, action, telemetry names.
//! - `modulator.rs` : the DSP, one `Modulator` (one control value per call), and the stage
//!   drawing (`View`, braille canvas, from params + telemetry).
//! - this file      : `ENTRY` ties them together; `p` names the param indices.
//!
//! A modulator sits in one of the track's three modulator slots. It owns all four strips
//! of its pages; where it points (TARGET) and how far (DEPTH) are the host's ROUTING page,
//! so the module never knows what it modulates. See `oqo-mod-lfo` for synced rates,
//! random shapes (seeded) and a view that draws from telemetry only.

mod desc;
mod modulator;

pub use desc::DESC;
use oqo_module::{InitCtx, ModuleEntry, ModuleInstance, View};

pub const ENTRY: ModuleEntry = ModuleEntry {
    desc: &DESC,
    create,
    view,
};

/// Runs on the control thread: allocate everything here, never in `process`.
/// `ctx.seed` is this track's seed: all randomness derives from it.
fn create(_ctx: &InitCtx) -> ModuleInstance {
    ModuleInstance::Modulator(Box::new(modulator::TplModulator::new()))
}

fn view() -> Box<dyn View> {
    Box::new(modulator::TplModView)
}

/// Param indices (positions in `DESC.params`): keep in step with `desc.rs`.
pub mod p {
    pub const RATE: usize = 0;
    pub const SHAPE: usize = 1;
}

/// Telemetry words (named in `DESC.telemetry`).
pub mod tel {
    /// The value returned in the latest call (`-1..=1`).
    pub const VALUE: usize = 0;
    /// Position in the cycle, `0..1`.
    pub const PHASE: usize = 1;
}
