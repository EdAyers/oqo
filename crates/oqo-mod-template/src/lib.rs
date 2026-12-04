//! The module template: `just new-module <name>` copies this crate to
//! `crates/oqo-mod-<name>` and registers it. It is a real, compiling module
//! (a sine with a harmonics control) that the harness tests on every
//! `just check`, so it always works as a starting point.
//!
//! Files, in the order you edit them:
//! - `desc.rs`  : the static declaration: params, pages, voices, telemetry names.
//! - `voice.rs` : the DSP, one `Voice` (the host allocates, steals, runs the envelope).
//! - `view.rs`  : the stage drawing (braille canvas), from params + telemetry.
//! - this file  : `ENTRY` ties them together; `p` names the param indices.
//!
//! Other kinds (sequencer, raw instrument, effect, modulator) implement the
//! other traits in `oqo-module`; `docs/writing-modules.md` says where to start.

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
            .map(|_| Box::new(voice::TemplateVoice::new(ctx.sample_rate)) as _)
            .collect(),
    )
}

fn view() -> Box<dyn View> {
    Box::new(view::TemplateView)
}

/// Param indices (positions in `DESC.params`): keep in step with `desc.rs`.
pub mod p {
    pub const TIMBRE: usize = 0;
    pub const FINE: usize = 1;
}
