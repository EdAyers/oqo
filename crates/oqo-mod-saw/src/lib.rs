//! SAW: the gesture-lab synth as the first oqo module (contract §13.1).
//! Two detuned polyBLEP saws + a sub sine → state-variable lowpass → drive.
//! One `Voice`; the host allocates voices and runs the amplitude envelope.
//!
//! Layout, as a template for `just new-module` (M2): `desc` (static
//! declaration), `voice` (DSP), `view` (stage drawing), and the `ENTRY`.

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

fn create(ctx: &InitCtx) -> ModuleInstance {
    let n = desc::VOICES as usize;
    ModuleInstance::Voiced(
        (0..n)
            .map(|_| Box::new(voice::SawVoice::new(ctx.sample_rate)) as _)
            .collect(),
    )
}

fn view() -> Box<dyn View> {
    Box::new(view::SawView)
}

/// Param indices (positions in `DESC.params`).
pub mod p {
    pub const CUTOFF: usize = 0;
    pub const RES: usize = 1;
    pub const ENV: usize = 2;
    pub const DRIVE: usize = 3;
    pub const DETUNE: usize = 4;
    pub const VIBRATO: usize = 5;
}
