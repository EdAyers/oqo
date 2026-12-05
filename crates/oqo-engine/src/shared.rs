//! What the engine publishes for the control/UI side: latest-value cells.

use crate::cell::Cell;
use oqo_module::{HostTelemetry, TELEMETRY_WORDS, Telemetry};

/// Words in the effective-param cell: 16 instrument params then 24 host params.
pub const PARAM_CELL: usize = 40;
pub const HOST_OFFSET: usize = 16;
/// Room for the host's params in that cell (`HOST_PARAMS` has 17).
pub const HOST_CELL: usize = PARAM_CELL - HOST_OFFSET;
/// Modulator slots per track.
pub const MOD_SLOTS: usize = 3;
/// Effect slots: colour, space (per track), glue (master).
pub const FX_SLOTS: usize = 3;
/// Words in a sequencer slot's effective-param cell (a module has ≤ 12 params).
pub const SEQ_CELL: usize = 12;

#[derive(Default)]
pub struct Shared {
    /// The instrument module's own snapshot.
    pub module: Cell<TELEMETRY_WORDS>,
    /// Effective PLAIN values (base + modulation) the DSP got.
    pub params: Cell<PARAM_CELL>,
    pub host: Cell<{ HostTelemetry::WORDS }>,
    /// Sequencer slots 0 (shape) and 1 (play): telemetry and effective params.
    pub seq: [Cell<TELEMETRY_WORDS>; 2],
    pub seq_params: [Cell<SEQ_CELL>; 2],
    /// Modulator slots: telemetry, effective params, and the value each produced last cell.
    pub modu: [Cell<TELEMETRY_WORDS>; MOD_SLOTS],
    pub mod_params: [Cell<SEQ_CELL>; MOD_SLOTS],
    pub mod_values: Cell<4>,
    /// Effect slots (colour, space, glue): telemetry and effective params.
    pub fx: [Cell<TELEMETRY_WORDS>; FX_SLOTS],
    pub fx_params: [Cell<SEQ_CELL>; FX_SLOTS],
}

/// What the view of a sequencer slot gets.
#[derive(Clone, Debug)]
pub struct SeqSnapshot {
    pub telemetry: Telemetry,
    /// Effective plain values of the module's params (padded to 12 with zeros).
    pub params: Vec<f32>,
}

/// What the view of a modulator slot gets, and what the strips need to show its motion.
#[derive(Clone, Debug)]
pub struct ModSnapshot {
    pub telemetry: Telemetry,
    pub params: Vec<f32>,
    /// What the modulator produced in the latest cell (`-1..=1`), before depth.
    pub value: f32,
}

/// One consistent-enough read of everything (each cell is read atomically,
/// the three cells are not read atomically together: fine for drawing).
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub module: Telemetry,
    pub host: HostTelemetry,
    /// Effective plain values of the instrument's params.
    pub params: Vec<f32>,
    /// Effective plain values of the host's params (ENV page).
    pub host_params: Vec<f32>,
    pub seq: [SeqSnapshot; 2],
    pub mods: [ModSnapshot; MOD_SLOTS],
    /// Colour, space, glue (zeros while the slot is empty).
    pub fx: [SeqSnapshot; FX_SLOTS],
}

impl Shared {
    pub fn snapshot(&self, n_params: usize, n_host: usize) -> Snapshot {
        let p = self.params.read();
        Snapshot {
            module: Telemetry {
                words: self.module.read(),
            },
            host: HostTelemetry::from_words(&self.host.read()),
            params: p[..n_params.min(HOST_OFFSET)].to_vec(),
            host_params: p[HOST_OFFSET..HOST_OFFSET + n_host.min(HOST_CELL)].to_vec(),
            seq: std::array::from_fn(|i| SeqSnapshot {
                telemetry: Telemetry {
                    words: self.seq[i].read(),
                },
                params: self.seq_params[i].read().to_vec(),
            }),
            mods: {
                let v = self.mod_values.read();
                std::array::from_fn(|i| ModSnapshot {
                    telemetry: Telemetry {
                        words: self.modu[i].read(),
                    },
                    params: self.mod_params[i].read().to_vec(),
                    value: v[i],
                })
            },
            fx: std::array::from_fn(|i| SeqSnapshot {
                telemetry: Telemetry {
                    words: self.fx[i].read(),
                },
                params: self.fx_params[i].read().to_vec(),
            }),
        }
    }
}
