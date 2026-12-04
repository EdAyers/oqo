//! ARP: a play sequencer. Held notes (keys, or a chord upstream) become a
//! stream of single notes on the clock grid: pattern up / down / up-down /
//! random (seeded per track), over 1-4 octaves, with a gate. Click = LATCH.
//!
//! Files: `desc.rs` (declaration), `seq.rs` (the `Sequencer`), `view.rs`.

mod desc;
mod seq;
mod view;

pub use desc::DESC;
use oqo_module::{InitCtx, ModuleEntry, ModuleInstance, View};

pub const ENTRY: ModuleEntry = ModuleEntry {
    desc: &DESC,
    create,
    view,
};

fn create(ctx: &InitCtx) -> ModuleInstance {
    ModuleInstance::Sequencer(Box::new(seq::ArpSeq::new(ctx.seed)))
}

fn view() -> Box<dyn View> {
    Box::new(view::ArpView::default())
}

/// Param indices (positions in `DESC.params`).
pub mod p {
    pub const RATE: usize = 0;
    pub const PATTERN: usize = 1;
    pub const GATE: usize = 2;
    pub const OCTS: usize = 3;
}

/// Telemetry words.
pub mod tel {
    /// Steps played so far (event counter: compare with `!=`).
    pub const STEPS: usize = 0;
    /// Notes held (physically, or latched).
    pub const HELD: usize = 1;
    pub const LATCHED: usize = 2;
    /// Position of the latest step in the pool (0..POOL_LEN).
    pub const PLAYHEAD: usize = 3;
    /// Notes in the pool (held x octaves).
    pub const POOL_LEN: usize = 4;
    /// 1 while the arp's note is sounding.
    pub const SOUNDING: usize = 5;
    /// First of `MAX_POOL` words: the pool's degrees, low to high.
    pub const POOL: usize = 8;
}
