//! FM: an oqo module. See docs/writing-modules.md.
//!
//! Files: `desc.rs` (declaration), `voice.rs` (DSP), `view.rs` (stage drawing).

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
            .map(|_| Box::new(voice::FmVoice::new(ctx.sample_rate)) as _)
            .collect(),
    )
}

fn view() -> Box<dyn View> {
    Box::new(view::FmView)
}

/// Param indices (positions in `DESC.params`): keep in step with `desc.rs`.
pub mod p {
    pub const RATIO: usize = 0;
    pub const INDEX: usize = 1;
    pub const FBACK: usize = 2;
    pub const SNAP: usize = 3;
}
