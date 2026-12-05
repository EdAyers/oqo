//! LFO: the first modulator. One bipolar control value per 64-frame cell, free-running
//! (RATE in Hz) with magnetic detents that lock it to the clock (bar ... 1/16T), six shapes including
//! sample-and-hold and smooth random (seeded per track), SKEW to bend the cycle and
//! PHASE to shift it. Click = RETRIG (restart the cycle).
//!
//! Files: `desc.rs` (declaration), `lfo.rs` (the `Modulator` and the shape function the
//! view shares), `view.rs`.

mod desc;
mod lfo;
mod view;

pub use desc::DESC;
pub use lfo::{Lfo, SNAP_TAU, shape};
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
    pub const SHAPE: usize = 1;
    pub const SKEW: usize = 2;
    pub const PHASE: usize = 3;
}

/// Telemetry words.
pub mod tel {
    /// The value produced in the latest cell (`-1..=1`).
    pub const VALUE: usize = 0;
    /// Position in the current cycle, `0..1` (including PHASE, before SKEW).
    pub const PHASE: usize = 1;
    /// Random values drawn so far (event counter: compare with `!=`).
    pub const DRAWS: usize = 2;
    /// The locked tempo division (index into `DIVS` plus one), 0 while the rate is free.
    pub const DIV: usize = 3;
    /// The rate in effect in Hz (the division's at the current tempo, or RATE).
    pub const HZ: usize = 4;
    /// First of `HIST_LEN` words: the random values, newest (this cycle's) first.
    pub const HIST: usize = 5;
    pub const HIST_LEN: usize = 8;
}
