//! Sample-accurate event placement on top of [`Synth`]. Allocation-free.
//!
//! Events carry an absolute target sample index on the stream timeline.
//! `render` splits the buffer at event boundaries so a key lands on exactly
//! its sample. Live and offline use the same code; only how the target index
//! is computed differs (host-time mapping live, log time offline).

use crate::synth::Synth;
use oqo_io::Key;

const CAP: usize = 256;

#[derive(Clone, Copy)]
struct Sched {
    target: u64,
    key: Key,
    down: bool,
}

pub struct Engine {
    synth: Synth,
    pending: [Sched; CAP],
    n: usize,
    /// Absolute index of the next sample to render.
    pub pos: u64,
    pub dropped: u32,
}

impl Engine {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            synth: Synth::new(sample_rate),
            pending: [Sched {
                target: 0,
                key: Key::Space,
                down: false,
            }; CAP],
            n: 0,
            pos: 0,
            dropped: 0,
        }
    }

    /// Schedule an event. Targets in the past fire at the start of the next block.
    pub fn push(&mut self, target: u64, key: Key, down: bool) {
        if self.n == CAP {
            self.dropped += 1;
            return;
        }
        // keep sorted by target (stable for equal targets)
        let mut i = self.n;
        while i > 0 && self.pending[i - 1].target > target {
            self.pending[i] = self.pending[i - 1];
            i -= 1;
        }
        self.pending[i] = Sched { target, key, down };
        self.n += 1;
    }

    /// Overwrite `out` (mono) with the next `out.len()` samples.
    pub fn render(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        let end = self.pos + out.len() as u64;
        let mut at = 0usize;
        let mut fired = 0usize;
        while fired < self.n && self.pending[fired].target < end {
            let ev = self.pending[fired];
            let off = (ev.target.max(self.pos) - self.pos) as usize;
            if off > at {
                self.synth.render(&mut out[at..off]);
                at = off;
            }
            if ev.down {
                self.synth.key_down(ev.key);
            } else {
                self.synth.key_up(ev.key);
            }
            fired += 1;
        }
        self.synth.render(&mut out[at..]);
        self.pending.copy_within(fired..self.n, 0);
        self.n -= fired;
        self.pos = end;
    }
}
