//! What the engine publishes for the control/UI side: latest-value cells.

use crate::cell::Cell;
use oqo_module::{HostTelemetry, TELEMETRY_WORDS, Telemetry};

/// Words in the effective-param cell: 16 instrument params then 16 host params.
pub const PARAM_CELL: usize = 32;
pub const HOST_OFFSET: usize = 16;

#[derive(Default)]
pub struct Shared {
    /// The instrument module's own snapshot.
    pub module: Cell<TELEMETRY_WORDS>,
    /// Effective PLAIN values (base + modulation) the DSP got.
    pub params: Cell<PARAM_CELL>,
    pub host: Cell<{ HostTelemetry::WORDS }>,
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
            host_params: p[HOST_OFFSET..HOST_OFFSET + n_host.min(HOST_OFFSET)].to_vec(),
        }
    }
}
