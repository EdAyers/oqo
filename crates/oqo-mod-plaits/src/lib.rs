//! PLAITS: Mutable Instruments' macro oscillator (24 engines) as an oqo instrument.
//! DSP is the vendored `mi-plaits-dsp` crate (MIT); see plans/dsp.md for the decisions.
//!
//! Files: `desc.rs` (declaration), `voice.rs` (block adapter), `view.rs` (stage drawing).

mod desc;
mod view;
mod voice;

pub use desc::DESC;
use oqo_module::{InitCtx, ModuleEntry, ModuleInstance, View};

pub const ENTRY: ModuleEntry = ModuleEntry {
    desc: &DESC,
    create,
    view,
};

/// Runs on the control thread: allocate everything here, never in `process`.
fn create(ctx: &InitCtx) -> ModuleInstance {
    let n = desc::VOICES as usize;
    ModuleInstance::Voiced(
        (0..n)
            .map(|_| voice::PlaitsVoice::boxed(ctx.sample_rate) as _)
            .collect(),
    )
}

fn view() -> Box<dyn View> {
    Box::new(view::PlaitsView::new())
}

/// Param indices (positions in `DESC.params`): keep in step with `desc.rs`.
pub mod p {
    pub const MODEL: usize = 0;
    pub const HARM: usize = 1;
    pub const TIMBRE: usize = 2;
    pub const MORPH: usize = 3;
}
