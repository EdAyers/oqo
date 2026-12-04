//! The sequencer template: `just new-module <name> --kind sequencer` copies this
//! crate to `crates/oqo-mod-<name>` and registers it. It is a real, compiling
//! sequencer (a harmoniser: every key also plays a second note a few scale
//! degrees up) that the harness tests on every `just check`.
//!
//! Files, in the order you edit them:
//! - `desc.rs` : the static declaration: params, pages, action, telemetry names.
//! - `seq.rs`  : the DSP, one `Sequencer` (notes in -> notes out), and the stage drawing
//!   (`View`, braille canvas, from params + telemetry); split it out when it grows.
//! - this file : `ENTRY` ties them together; `p` names the param indices.
//!
//! A sequencer sits in one of the track's two slots (shape, then play) between
//! the keys and the instrument. The clock (`ctx.transport`) is the host's; see
//! `oqo-mod-arp` for a module that steps on it and `oqo-mod-chord` for one that
//! holds notes across blocks (strum).

mod desc;
mod seq;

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
    ModuleInstance::Sequencer(Box::new(seq::TplSeq::new()))
}

fn view() -> Box<dyn View> {
    Box::new(seq::TplView)
}

/// Param indices (positions in `DESC.params`): keep in step with `desc.rs`.
pub mod p {
    pub const INTERVAL: usize = 0;
    pub const VELOCITY: usize = 1;
}

/// Telemetry words (named in `DESC.telemetry`).
pub mod tel {
    /// Notes started so far (an event counter: compare with `!=`, it wraps).
    pub const NOTES: usize = 0;
    /// Keys held right now.
    pub const HELD: usize = 1;
}
