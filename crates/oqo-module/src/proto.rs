//! Engine ⇄ control messages (one `rtrb` ring each way).

use crate::module::{ActionPhase, ModuleDesc, ModuleInstance};
use crate::note::{NoteMsg, Scale};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Slot {
    Sequencer(u8),
    Instrument,
    Colour,
    Space,
    Modulator(u8),
    /// Host-owned params of the track's instrument: envelope page, shift settings.
    Host,
    Master,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ParamAddr {
    pub track: u8,
    pub slot: Slot,
    pub param: u16,
}

/// Most params a module can carry across a swap (3 pages of 4). A fixed array, not a
/// `Vec`, so the engine never frees heap memory on the audio thread when it consumes
/// the command.
pub const MAX_SWAP_PARAMS: usize = 12;

/// Control → engine. `at`: host-clock sample index (`None` = next sub-block).
#[non_exhaustive]
pub enum Command {
    /// Sets the BASE value (strip, motion playback, preset) in normalised units.
    SetParam {
        addr: ParamAddr,
        norm: f32,
        at: Option<u64>,
    },
    Note {
        track: u8,
        msg: NoteMsg,
        at: Option<u64>,
    },
    Action {
        track: u8,
        slot: Slot,
        phase: ActionPhase,
        at: Option<u64>,
    },
    SetScale(Scale),
    SetTempo {
        bpm: f32,
    },
    /// Modulator slot → target (one each), depth is bipolar `-1..=1`.
    SetMod {
        track: u8,
        slot: u8,
        target: Option<ParamAddr>,
        depth: f32,
    },
    /// Hand over a freshly built module (`desc` is its descriptor); the engine crossfades
    /// (~20 ms: equal power for instruments and effects, a lerp for modulators, a
    /// force-release for sequencers) and returns the old one as `Reply::Retired`.
    /// `params_norm` are the new module's BASE values, normalised (the control side
    /// carries values across by param id); entries past `desc.params.len()` are ignored.
    /// An empty effect/sequencer slot is filled by the same command.
    Swap {
        track: u8,
        slot: Slot,
        desc: &'static ModuleDesc,
        module: ModuleInstance,
        params_norm: [f32; MAX_SWAP_PARAMS],
        at: Option<u64>,
    },
    /// Empties an effect or sequencer slot (bypass; a fade to dry for effects, a
    /// force-release for sequencers); the module comes back as `Reply::Retired`.
    Clear {
        track: u8,
        slot: Slot,
        at: Option<u64>,
    },
}

/// Engine → control (everything else, telemetry, is a latest-value cell per slot).
#[non_exhaustive]
pub enum Reply {
    /// Old module after a swap: drop it off the audio thread.
    Retired(ModuleInstance),
    Dropped {
        events: u32,
        commands: u32,
    },
}

impl Command {
    /// Re-stamps a timed command (`SetParam`, `Note`, `Action`, `Swap`, `Clear`) with a host-clock
    /// sample index. Offline replay uses it to place live-style `at: None`
    /// commands on the exact sample of their input event. Others are untouched.
    pub fn set_at(&mut self, new: Option<u64>) {
        match self {
            Command::SetParam { at, .. }
            | Command::Note { at, .. }
            | Command::Action { at, .. }
            | Command::Swap { at, .. }
            | Command::Clear { at, .. } => *at = new,
            _ => {}
        }
    }
}
