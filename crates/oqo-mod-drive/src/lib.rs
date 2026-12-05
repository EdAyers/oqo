//! DRIVE: a colour effect (saturation / fold), one engine page of four params.
//! Files: `desc.rs` (declaration), `fx.rs` (the `Effect`), `view.rs` (the transfer curve).

mod desc;
mod fx;
mod view;

pub use desc::DESC;
pub use fx::{shape, transfer};
use oqo_module::{InitCtx, ModuleEntry, ModuleInstance, View};

pub const ENTRY: ModuleEntry = ModuleEntry {
    desc: &DESC,
    create,
    view,
};

fn create(ctx: &InitCtx) -> ModuleInstance {
    ModuleInstance::Effect(Box::new(fx::Drive::new(ctx.sample_rate)))
}

fn view() -> Box<dyn View> {
    Box::new(view::DriveView)
}

/// Param indices (positions in `DESC.params`).
pub mod p {
    pub const DRIVE: usize = 0;
    pub const SHAPE: usize = 1;
    pub const TONE: usize = 2;
    pub const MIX: usize = 3;
}

/// Telemetry words.
pub mod tel {
    /// Input peak since the last call.
    pub const IN: usize = 0;
    /// Output peak since the last call.
    pub const OUT: usize = 1;
}
