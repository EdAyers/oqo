//! DELAY: a space effect, a ping-pong echo locked to the song tempo. One engine page of
//! four params. Files: `desc.rs` (declaration, the tempo detents), `fx.rs` (the `Effect`),
//! `view.rs` (the echoes on a beat grid).

mod desc;
mod fx;
mod view;

pub use desc::{DESC, DIVISIONS, snap};
use oqo_module::{InitCtx, ModuleEntry, ModuleInstance, View};

pub const ENTRY: ModuleEntry = ModuleEntry {
    desc: &DESC,
    create,
    view,
};

fn create(ctx: &InitCtx) -> ModuleInstance {
    ModuleInstance::Effect(Box::new(fx::Delay::new(ctx.sample_rate)))
}

fn view() -> Box<dyn View> {
    Box::new(view::DelayView)
}

/// Param indices (positions in `DESC.params`).
pub mod p {
    pub const TIME: usize = 0;
    pub const FEEDBK: usize = 1;
    pub const TONE: usize = 2;
    pub const MIX: usize = 3;
}

/// Telemetry words.
pub mod tel {
    /// Input level (peak of the mono sum) since the last call.
    pub const IN: usize = 0;
    /// Wet level (peak) since the last call.
    pub const WET: usize = 1;
    /// The delay time in effect, in seconds (after the tempo detents and the slew).
    pub const SECONDS: usize = 2;
    /// Echoes that went round: counts blocks in which the tail still rang.
    pub const RINGING: usize = 3;
}
