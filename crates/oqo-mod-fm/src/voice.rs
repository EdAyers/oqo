use crate::desc::{RATIOS, TEL_VOICE0};
use crate::p;
use oqo_module::{Stereo, Telemetry, Voice, VoiceCtx, VoiceStart, VoiceStatus};
use std::f32::consts::TAU;

fn midi_hz(m: f32) -> f32 {
    440.0 * ((m - 69.0) / 12.0).exp2()
}

/// Two-operator FM: a sine modulator (with self-feedback) phase-modulates a sine carrier.
pub struct FmVoice {
    sr: f32,
    pc: f32,
    pm: f32,
    fb: f32,
    /// own index envelope: 1 at note start, decays ~0.4 s (chunk-independent)
    sweep: f32,
}

impl FmVoice {
    pub fn new(sr: f32) -> Self {
        Self {
            sr,
            pc: 0.0,
            pm: 0.0,
            fb: 0.0,
            sweep: 1.0,
        }
    }
}

impl Voice for FmVoice {
    fn start(&mut self, _note: &VoiceStart, _ctx: &VoiceCtx) {
        self.pc = 0.0;
        self.pm = 0.0;
        self.fb = 0.0;
        self.sweep = 1.0;
    }

    fn process(&mut self, ctx: &VoiceCtx, out: &mut Stereo, tel: &mut Telemetry) -> VoiceStatus {
        let n = ctx.frames;
        let ratio = RATIOS[ctx.params.index(p::RATIO).min(RATIOS.len() - 1)];
        let index = ctx.params.ramp(p::INDEX);
        let fback = ctx.params.ramp(p::FBACK);
        let snap = ctx.params.ramp(p::SNAP);
        let decay = (-1.0 / (0.4 * self.sr)).exp();
        let mut eff = 0.0f32;
        for i in 0..n {
            let hz = midi_hz(ctx.pitch.at(i, n));
            let env = self.sweep;
            self.sweep *= decay;
            let s = snap.at(i, n);
            // index follows the envelope by SNAP: bright attack, mellow tail
            eff = index.at(i, n) * (1.0 - s + s * env);
            self.pc = (self.pc + hz / self.sr).fract();
            self.pm = (self.pm + hz * ratio / self.sr).fract();
            let m = (self.pm * TAU + 1.0 * fback.at(i, n) * self.fb).sin();
            self.fb = 0.5 * (self.fb + m); // averaged: keeps feedback from going noisy
            let y = 0.3 * (self.pc * TAU + eff * m).sin();
            out.l[i] += y;
            out.r[i] += y;
        }
        tel.words[TEL_VOICE0 + ctx.index] = eff;
        VoiceStatus::Active
    }

    fn reset(&mut self) {
        self.pc = 0.0;
        self.pm = 0.0;
        self.fb = 0.0;
        self.sweep = 1.0;
    }
}
