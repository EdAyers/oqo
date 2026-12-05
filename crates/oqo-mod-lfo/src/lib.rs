//! LFO: the first modulator. One bipolar control value per 64-frame cell, free-running
//! (RATE, Hz) or locked to the clock (SYNC: bar ... 1/16T), six shapes including
//! sample-and-hold and smooth random (seeded per track), SKEW to bend the cycle and
//! PHASE to shift it. Click = RETRIG (restart the cycle).
//!
//! Files: `desc.rs` (declaration), `lfo.rs` (the `Modulator` and the shape function the
//! view shares), `view.rs`.

mod desc;
mod lfo;
mod view;

pub use desc::DESC;
pub use lfo::shape;
use oqo_module::{InitCtx, ModuleEntry, ModuleInstance, View};

pub const ENTRY: ModuleEntry = ModuleEntry {
    desc: &DESC,
    create,
    view,
};

fn create(ctx: &InitCtx) -> ModuleInstance {
    ModuleInstance::Modulator(Box::new(lfo::Lfo::new(ctx.sample_rate, ctx.seed)))
}

fn view() -> Box<dyn View> {
    Box::new(view::LfoView)
}

/// Param indices (positions in `DESC.params`).
pub mod p {
    pub const RATE: usize = 0;
    pub const SYNC: usize = 1;
    pub const SHAPE: usize = 2;
    pub const SKEW: usize = 3;
    pub const PHASE: usize = 4;
}

/// Telemetry words.
pub mod tel {
    /// The value produced in the latest cell (`-1..=1`).
    pub const VALUE: usize = 0;
    /// Position in the current cycle, `0..1` (including PHASE, before SKEW).
    pub const PHASE: usize = 1;
    /// Random values drawn so far (event counter: compare with `!=`).
    pub const DRAWS: usize = 2;
    /// First of `HIST_LEN` words: the random values, newest (this cycle's) first.
    pub const HIST: usize = 3;
    pub const HIST_LEN: usize = 8;
}
