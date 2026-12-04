//! Sample-accurate event placement on top of [`GSynth`]. Allocation-free:
//! fixed sorted array of pending events, buffer split at event boundaries.

use crate::session::AudioMsg;
use crate::synth::GSynth;

const CAP: usize = 512;

#[derive(Clone, Copy)]
struct Sched {
    target: u64,
    msg: AudioMsg,
}

pub struct Engine {
    synth: GSynth,
    pending: [Sched; CAP],
    n: usize,
    /// Absolute index of the next sample to render.
    pub pos: u64,
    pub dropped: u32,
}

impl Engine {
    pub fn new(sample_rate: u32) -> Self {
        Self {
            synth: GSynth::new(sample_rate),
            pending: [Sched {
                target: 0,
                msg: AudioMsg::Params([0.0; crate::synth::N_PARAMS]),
            }; CAP],
            n: 0,
            pos: 0,
            dropped: 0,
        }
    }

    /// Targets in the past fire at the start of the next block.
    pub fn push(&mut self, target: u64, msg: AudioMsg) {
        if self.n == CAP {
            self.dropped += 1;
            return;
        }
        let mut i = self.n;
        while i > 0 && self.pending[i - 1].target > target {
            self.pending[i] = self.pending[i - 1];
            i -= 1;
        }
        self.pending[i] = Sched { target, msg };
        self.n += 1;
    }

    pub fn active_voices(&self) -> usize {
        self.synth.active_voices()
    }

    /// Overwrite `out` (mono) with the next samples.
    pub fn render(&mut self, out: &mut [f32]) {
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
            match ev.msg {
                AudioMsg::Key { key, down: true } => self.synth.key_down(key),
                AudioMsg::Key { key, down: false } => self.synth.key_up(key),
                AudioMsg::Params(p) => self.synth.set_params(p),
            }
            fired += 1;
        }
        self.synth.render(&mut out[at..]);
        self.pending.copy_within(fired..self.n, 0);
        self.n -= fired;
        self.pos = end;
    }
}
