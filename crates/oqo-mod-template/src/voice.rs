use crate::desc::TEL_VOICE0;
use crate::p;
use oqo_module::{Stereo, Telemetry, Voice, VoiceCtx, VoiceStart, VoiceStatus};
use std::f32::consts::TAU;

fn midi_hz(m: f32) -> f32 {
    440.0 * ((m - 69.0) / 12.0).exp2()
}

/// One voice. The host owns the note: it calls `start`, then `process` once per
/// sub-block of 1..=64 frames (any length, not always 64), and multiplies your
/// output by the envelope. State lives here as plain fields: no heap in `process`.
pub struct TemplateVoice {
    sr: f32,
    phase: f32,
}

impl TemplateVoice {
    pub fn new(sr: f32) -> Self {
        Self { sr, phase: 0.0 }
    }
}

impl Voice for TemplateVoice {
    fn start(&mut self, _note: &VoiceStart, _ctx: &VoiceCtx) {
        self.phase = 0.0;
    }

    fn process(&mut self, ctx: &VoiceCtx, out: &mut Stereo, tel: &mut Telemetry) -> VoiceStatus {
        let n = ctx.frames;
        // Params arrive as plain values with a ramp from the previous block:
        // `ramp.at(i, n)` is the smooth per-sample value, `params.get(i)` the end value.
        let timbre = ctx.params.ramp(p::TIMBRE);
        let fine = ctx.params.ramp(p::FINE);
        let mut peak = 0.0f32;
        for i in 0..n {
            // pitch is fractional MIDI incl. glide and bend, also ramped
            let midi =
                ctx.pitch.from + (ctx.pitch.to - ctx.pitch.from) * (i as f32 + 1.0) / n as f32;
            let hz = midi_hz(midi + fine.at(i, n) / 100.0);
            self.phase = (self.phase + hz / self.sr).fract();
            // sine, pushed into a soft clipper: TIMBRE adds harmonics
            let drive = 1.0 + 9.0 * timbre.at(i, n);
            let s = (self.phase * TAU).sin();
            let y = 0.3 * (s * drive).tanh() / drive.tanh();
            // ADD to the output (the host sums voices); both channels = mono
            out.l[i] += y;
            out.r[i] += y;
            peak = peak.max(y.abs());
        }
        // Telemetry: write only your own slice (`ctx.index`), latest value wins.
        tel.words[TEL_VOICE0 + ctx.index] = peak;
        // Under EnvPolicy::Host the host frees the voice when its release ends.
        VoiceStatus::Active
    }

    fn reset(&mut self) {
        self.phase = 0.0;
    }
}
