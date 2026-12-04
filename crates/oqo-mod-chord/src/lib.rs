//! CHORD: a shape sequencer. One key becomes a diatonic chord, stacked in scale
//! degrees (so it is right in any scale the SONG page picks). ctrl adds a 7th,
//! opt turns the chord to sus4; the strips set the persistent version (size,
//! sus, inversion, voicing, strum).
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
    ModuleInstance::Sequencer(Box::new(seq::ChordSeq::new(ctx.sample_rate)))
}

fn view() -> Box<dyn View> {
    Box::new(view::ChordView::default())
}

/// Param indices (positions in `DESC.params`).
pub mod p {
    pub const SIZE: usize = 0;
    pub const SUS: usize = 1;
    pub const INV: usize = 2;
    pub const VOICING: usize = 3;
    pub const STRUM: usize = 4;
}

/// Telemetry words.
pub mod tel {
    /// Root degree of the latest chord.
    pub const ROOT: usize = 0;
    /// Notes in the latest chord.
    pub const COUNT: usize = 1;
    /// Chords played so far (an event counter: compare with `!=`).
    pub const CHORDS: usize = 2;
    /// Keys currently holding a chord.
    pub const HELD: usize = 3;
    /// First of `MAX_NOTES` words: the degrees of the latest chord, low to high.
    pub const DEGREES: usize = 8;
}
