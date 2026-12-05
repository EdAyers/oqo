//! REVERB: an oqo effect. See docs/writing-modules.md.
//!
//! Files: `desc.rs` (declaration), `fx.rs` (the `Effect` and its view).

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
    ModuleInstance::Effect(Box::new(fx::ReverbFx::new(ctx.sample_rate)))
}

fn view() -> Box<dyn View> {
    Box::new(fx::ReverbView::new())
}

/// Param indices (positions in `DESC.params`): keep in step with `desc.rs`.
pub mod p {
    pub const SIZE: usize = 0;
    pub const DECAY: usize = 1;
    pub const TONE: usize = 2;
    pub const MIX: usize = 3;
}

/// Telemetry words (named in `DESC.telemetry`).
pub mod tel {
    /// Wet signal peak since the last call.
    pub const WET: usize = 0;
    /// Tail level: the loudest tank node over the last ~60 ms.
    pub const TAIL: usize = 1;
    /// 0..1: how frozen the room is (DECAY's top end).
    pub const FREEZE: usize = 2;
}
