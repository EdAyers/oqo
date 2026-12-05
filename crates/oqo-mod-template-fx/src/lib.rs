//! The effect template: `just new-module <name> --kind effect --slot colour|space|glue` copies this crate to
//! `crates/oqo-mod-<name>` and registers it. It is a real, compiling effect (a one-pole
//! lowpass with a dry/wet MIX, in the colour slot) that the harness tests on every
//! `just check`.
//!
//! Files, in the order you edit them:
//! - `desc.rs` : the static declaration: params (one page of up to 4), which slot it
//!   fits (colour, space or glue), telemetry names.
//! - `fx.rs`   : the DSP, one `Effect` (audio in place), and the stage drawing (`View`).
//! - this file : `ENTRY` ties them together; `p` names the param indices.
//!
//! An effect sits in the colour slot or the space slot of a track, or the master's glue
//! slot, and runs on whatever comes out of the instrument (or the effect before it); an
//! empty slot is a bypass. Swapping it in and out is click-free: the host crossfades
//! (20 ms), so `create` can start from a clean state and nothing has to fade by hand.
//! See `oqo-mod-delay` for tempo sync, a tail and `silent()`.

mod desc;
mod fx;

pub use desc::DESC;
use oqo_module::{InitCtx, ModuleEntry, ModuleInstance, View};

pub const ENTRY: ModuleEntry = ModuleEntry {
    desc: &DESC,
    create,
    view,
};

/// Runs on the control thread: allocate everything `process` needs here (delay lines,
/// tables), never in `process`. `ctx.sample_rate` sizes it; `ctx.seed` seeds any noise.
fn create(ctx: &InitCtx) -> ModuleInstance {
    ModuleInstance::Effect(Box::new(fx::TplFx::new(ctx.sample_rate)))
}

fn view() -> Box<dyn View> {
    Box::new(fx::TplFxView)
}

/// Param indices (positions in `DESC.params`): keep in step with `desc.rs`.
pub mod p {
    pub const CUTOFF: usize = 0;
    pub const MIX: usize = 1;
}

/// Telemetry words (named in `DESC.telemetry`).
pub mod tel {
    /// Output peak since the last call.
    pub const OUT: usize = 0;
}
