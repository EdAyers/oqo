//! GLUE: the master's bus compressor. Gentle, stereo-linked, soft knee, a fixed 10 ms
//! attack so transients get through. One engine page of four params.
//! Files: `desc.rs` (declaration), `fx.rs` (the `Effect`), `view.rs` (the transfer curve).

mod desc;
mod fx;
mod view;

pub use desc::DESC;
pub use fx::reduction_db;
use oqo_module::{InitCtx, ModuleEntry, ModuleInstance, View};

pub const ENTRY: ModuleEntry = ModuleEntry {
    desc: &DESC,
    create,
    view,
};

fn create(ctx: &InitCtx) -> ModuleInstance {
    ModuleInstance::Effect(Box::new(fx::Glue::new(ctx.sample_rate)))
}

fn view() -> Box<dyn View> {
    Box::new(view::GlueView)
}

/// Param indices (positions in `DESC.params`).
pub mod p {
    pub const THRESH: usize = 0;
    pub const RATIO: usize = 1;
    pub const RELEASE: usize = 2;
    pub const MAKEUP: usize = 3;
}

/// Telemetry words.
pub mod tel {
    /// Gain reduction in dB (positive), the most in the latest call.
    pub const REDUCTION: usize = 0;
    /// Detector level in dB.
    pub const LEVEL: usize = 1;
    /// Output peak since the last call.
    pub const OUT: usize = 2;
}
