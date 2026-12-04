use crate::desc::{TEL_CUTOFF, TEL_DRIVE, TEL_Q, TEL_VOICE0};
use crate::p;
use oqo_module::{Stereo, Telemetry, Voice, VoiceCtx, VoiceStart, VoiceStatus};
use std::f32::consts::{PI, TAU};

const COEF_EVERY: u32 = 16;
const VIBRATO_HZ: f32 = 5.5;

fn tanh_approx(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}

fn blep(t: f32, dt: f32) -> f32 {
    if t < dt {
        let x = t / dt;
        x + x - x * x - 1.0
    } else if t > 1.0 - dt {
        let x = (t - 1.0) / dt;
        x * x + x + x + 1.0
    } else {
        0.0
    }
}

fn saw(phase: f32, dt: f32) -> f32 {
    2.0 * phase - 1.0 - blep(phase, dt)
}

fn midi_hz(m: f32) -> f32 {
    440.0 * ((m - 69.0) / 12.0).exp2()
}

pub struct SawVoice {
    sr: f32,
    p1: f32,
    p2: f32,
    ps: f32,
    lfo: f32,
    ctr: u32,
    ic1: f32,
    ic2: f32,
    // cached filter coefficients
    g: f32,
    k: f32,
    a1: f32,
    a2: f32,
    a3: f32,
}

impl SawVoice {
    pub fn new(sr: f32) -> Self {
        Self {
            sr,
            p1: 0.0,
            p2: 0.0,
            ps: 0.0,
            lfo: 0.0,
            ctr: 0,
            ic1: 0.0,
            ic2: 0.0,
            g: 0.0,
            k: 1.0,
            a1: 0.0,
            a2: 0.0,
            a3: 0.0,
        }
    }
}

impl Voice for SawVoice {
    fn start(&mut self, _note: &VoiceStart, _ctx: &VoiceCtx) {
        // fresh oscillators and LFO; keep the filter state so a steal clicks less
        self.p1 = 0.0;
        self.p2 = 0.0;
        self.ps = 0.0;
        self.lfo = 0.0;
        self.ctr = 0;
    }

    fn process(&mut self, ctx: &VoiceCtx, out: &mut Stereo, tel: &mut Telemetry) -> VoiceStatus {
        let n = ctx.frames;
        let sr = self.sr;
        let (cut, res, envamt, drive, detune, vib) = (
            ctx.params.ramp(p::CUTOFF),
            ctx.params.ramp(p::RES),
            ctx.params.ramp(p::ENV),
            ctx.params.ramp(p::DRIVE),
            ctx.params.ramp(p::DETUNE),
            ctx.params.ramp(p::VIBRATO),
        );
        // pitch is linear in semitones per sub-block (glide): exp2 per frame keeps the
        // output independent of where the host cuts it
        let gliding = ctx.pitch.from != ctx.pitch.to;
        let hz_const = midi_hz(ctx.pitch.to);
        let mut peak = 0.0f32;
        for i in 0..n {
            let hz_base = if gliding {
                midi_hz(ctx.pitch.at(i, n))
            } else {
                hz_const
            };
            let det = detune.at(i, n);
            let vib_c = vib.at(i, n) * (self.lfo * TAU).sin();
            self.lfo += VIBRATO_HZ / sr;
            if self.lfo >= 1.0 {
                self.lfo -= 1.0;
            }
            let f = hz_base * (vib_c / 1200.0).exp2();
            let f1 = f * (det / 1200.0).exp2();
            let f2 = f * (-det / 1200.0).exp2();
            let (d1, d2, d3) = (f1 / sr, f2 / sr, f * 0.5 / sr);
            let s1 = saw(self.p1, d1);
            let s2 = saw(self.p2, d2);
            let sub = (self.ps * TAU).sin();
            self.p1 = (self.p1 + d1).fract();
            self.p2 = (self.p2 + d2).fract();
            self.ps = (self.ps + d3).fract();
            let x = 0.45 * s1 + 0.45 * s2 + 0.3 * sub;

            let dg = drive.at(i, n);

            // TPT state-variable lowpass; coefficients refreshed every COEF_EVERY samples
            if self.ctr.is_multiple_of(COEF_EVERY) {
                let key_track = (hz_base / 261.6).powf(0.4);
                let fc = (cut.at(i, n) * (envamt.at(i, n) * ctx.env.at(i, n)).exp2() * key_track)
                    .min(sr * 0.45);
                self.g = (PI * fc / sr).tan();
                self.k = 0.55 / res.at(i, n);
                self.a1 = 1.0 / (1.0 + self.g * (self.g + self.k));
                self.a2 = self.g * self.a1;
                self.a3 = self.g * self.a2;
            }
            let v3 = x - self.ic2;
            let v1 = self.a1 * self.ic1 + self.a2 * v3;
            let v2 = self.ic2 + self.a2 * self.ic1 + self.a3 * v3;
            self.ic1 = 2.0 * v1 - self.ic1;
            self.ic2 = 2.0 * v2 - self.ic2;
            // drive after the filter: saturating the filtered tone re-adds harmonics
            let y = tanh_approx(v2 * dg) / dg.powf(0.35);
            out.l[i] += y;
            out.r[i] += y;
            peak = peak.max(y.abs());
            self.ctr = self.ctr.wrapping_add(1);
        }
        // telemetry: module-wide words (identical from every voice) + my own level
        tel.words[TEL_CUTOFF] = cut.to;
        tel.words[TEL_Q] = res.to;
        tel.words[TEL_DRIVE] = drive.to;
        tel.words[TEL_VOICE0 + ctx.index] = peak * ctx.env.to;
        VoiceStatus::Active
    }

    fn reset(&mut self) {
        *self = SawVoice::new(self.sr);
    }
}
