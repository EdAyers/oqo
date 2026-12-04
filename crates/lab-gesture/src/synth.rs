//! Gesture-lab synth: 8 voices of (two detuned polyBLEP saws + sub sine) →
//! state-variable lowpass → drive, with six continuous params that are each
//! meant to be obvious to the ear. Allocation-free; output does not depend on
//! how the buffer is chunked (smoothing is per sample, filter coefficients
//! refresh on a per-voice sample counter).

use oqo_io::Key;

pub const N_PARAMS: usize = 6;
pub const PARAM_NAMES: [&str; N_PARAMS] = ["CUTOFF", "RES", "DECAY", "DRIVE", "DETUNE", "VIBRATO"];
pub const CUTOFF: usize = 0;
pub const RES: usize = 1;
pub const DECAY: usize = 2;
pub const DRIVE: usize = 3;
pub const DETUNE: usize = 4;
pub const VIBRATO: usize = 5;
/// Values at start (each 0..=1).
pub const DEFAULTS: [f32; N_PARAMS] = [0.55, 0.25, 0.45, 0.15, 0.2, 0.0];

const VOICES: usize = 8;
const GAIN: f32 = 0.16;
const SMOOTH_S: f32 = 0.005;
const COEF_EVERY: u32 = 16;
const BASE_NOTE: u8 = 48; // Z = C3

/// Isomorphic fourths grid on the three letter rows: Z row lowest, each row up
/// is +5 semitones, each key right +1. The number row is not a note row (it
/// selects mappings).
pub fn key_to_note(key: Key) -> Option<u8> {
    let (row, col) = key.grid_position()?;
    (row >= 1).then(|| BASE_NOTE + col + 5 * (3 - row))
}

pub fn note_to_hz(note: u8) -> f32 {
    440.0 * 2f32.powf((note as f32 - 69.0) / 12.0)
}

/// Parameter → physical meaning, shared by synth and the display.
pub fn describe(p: usize, v: f32) -> String {
    match p {
        CUTOFF => format!("{:.0}Hz", cutoff_hz(v)),
        RES => format!("Q{:.1}", 0.55 / damping(v)),
        DECAY => format!("{:.2}s", decay_s(v)),
        DRIVE => format!("{:.0}x", drive_gain(v)),
        DETUNE => format!("{:.0}c", detune_cents(v)),
        _ => format!("{:.0}c", vibrato_cents(v)),
    }
}

fn cutoff_hz(v: f32) -> f32 {
    90.0 * 2f32.powf(v * 7.2)
}
fn damping(v: f32) -> f32 {
    // 1.6 (no resonance) .. 0.06 (screaming)
    1.6 * (0.06f32 / 1.6).powf(v)
}
fn decay_s(v: f32) -> f32 {
    0.04 * 2f32.powf(v * 6.2)
}
fn drive_gain(v: f32) -> f32 {
    1.0 + v * v * 24.0
}
fn detune_cents(v: f32) -> f32 {
    v * 45.0
}
fn vibrato_cents(v: f32) -> f32 {
    v * v * 90.0
}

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

#[derive(Clone, Copy)]
struct Voice {
    key: Option<Key>,
    hz: f32,
    p1: f32,
    p2: f32,
    ps: f32,
    amp: f32,
    fenv: f32,
    released: bool,
    age: u64,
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

const IDLE: Voice = Voice {
    key: None,
    hz: 0.0,
    p1: 0.0,
    p2: 0.0,
    ps: 0.0,
    amp: 0.0,
    fenv: 0.0,
    released: false,
    age: 0,
    ctr: 0,
    ic1: 0.0,
    ic2: 0.0,
    g: 0.0,
    k: 0.0,
    a1: 0.0,
    a2: 0.0,
    a3: 0.0,
};

pub struct GSynth {
    voices: [Voice; VOICES],
    sr: f32,
    smooth: [f32; N_PARAMS],
    target: [f32; N_PARAMS],
    smooth_a: f32,
    lfo: f32,
    clock: u64,
}

impl GSynth {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate as f32;
        Self {
            voices: [IDLE; VOICES],
            sr,
            smooth: DEFAULTS,
            target: DEFAULTS,
            smooth_a: 1.0 - (-1.0 / (SMOOTH_S * sr)).exp(),
            lfo: 0.0,
            clock: 0,
        }
    }

    pub fn set_params(&mut self, p: [f32; N_PARAMS]) {
        self.target = p;
    }

    pub fn key_down(&mut self, key: Key) {
        let Some(note) = key_to_note(key) else { return };
        self.clock += 1;
        let idx = self
            .voices
            .iter()
            .position(|v| v.key == Some(key))
            .or_else(|| self.voices.iter().position(|v| v.key.is_none()))
            .unwrap_or_else(|| (0..VOICES).min_by_key(|&i| self.voices[i].age).unwrap_or(0));
        let old = self.voices[idx];
        self.voices[idx] = Voice {
            key: Some(key),
            hz: note_to_hz(note),
            amp: 0.0,
            fenv: 1.0,
            age: self.clock,
            // keep filter state when stealing so the click is small
            ic1: old.ic1,
            ic2: old.ic2,
            ..IDLE
        };
    }

    pub fn key_up(&mut self, key: Key) {
        for v in &mut self.voices {
            if v.key == Some(key) {
                v.released = true;
            }
        }
    }

    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.key.is_some()).count()
    }

    /// Overwrite `out` (mono) with the next samples.
    pub fn render(&mut self, out: &mut [f32]) {
        out.fill(0.0);
        let mut start = 0;
        while start < out.len() {
            let n = (out.len() - start).min(16);
            let mut ps = [[0.0f32; N_PARAMS]; 16];
            let mut lfo = [0.0f32; 16];
            for i in 0..n {
                for p in 0..N_PARAMS {
                    self.smooth[p] += (self.target[p] - self.smooth[p]) * self.smooth_a;
                }
                ps[i] = self.smooth;
                lfo[i] = (self.lfo * std::f32::consts::TAU).sin();
                self.lfo += 5.5 / self.sr;
                if self.lfo >= 1.0 {
                    self.lfo -= 1.0;
                }
            }
            for v in &mut self.voices {
                if v.key.is_some() {
                    voice_run(v, self.sr, &ps[..n], &lfo[..n], &mut out[start..start + n]);
                }
            }
            start += n;
        }
        for s in out.iter_mut() {
            *s = tanh_approx(*s * GAIN * 2.2);
        }
    }
}

fn voice_run(v: &mut Voice, sr: f32, ps: &[[f32; N_PARAMS]], lfo: &[f32], out: &mut [f32]) {
    for (i, o) in out.iter_mut().enumerate() {
        let p = &ps[i];
        // envelopes
        let tc = decay_s(p[DECAY]);
        let dec = 1.0 / (tc * sr);
        if v.released {
            let rel = 1.0 / ((0.03 + 0.4 * p[DECAY]) * sr);
            v.amp -= v.amp * rel * 4.0;
            if v.amp < 1e-4 {
                *v = IDLE;
                return;
            }
        } else if v.ctr < 96 {
            v.amp = (v.amp + 1.0 / 96.0).min(1.0); // 2 ms attack
        } else {
            v.amp += (0.12 - v.amp) * dec * 1.0;
        }
        v.fenv -= v.fenv * dec * 1.5;

        // oscillators
        let det = detune_cents(p[DETUNE]);
        let vib = vibrato_cents(p[VIBRATO]) * lfo[i];
        let f = v.hz * 2f32.powf(vib / 1200.0);
        let f1 = f * 2f32.powf(det / 1200.0);
        let f2 = f * 2f32.powf(-det / 1200.0);
        let (d1, d2, d3) = (f1 / sr, f2 / sr, f * 0.5 / sr);
        let s1 = saw(v.p1, d1);
        let s2 = saw(v.p2, d2);
        let sub = (v.ps * std::f32::consts::TAU).sin();
        v.p1 = (v.p1 + d1).fract();
        v.p2 = (v.p2 + d2).fract();
        v.ps = (v.ps + d3).fract();
        let x = 0.45 * s1 + 0.45 * s2 + 0.3 * sub;

        let dg = drive_gain(p[DRIVE]);

        // filter (TPT SVF lowpass), coefficients refreshed every COEF_EVERY samples
        if v.ctr.is_multiple_of(COEF_EVERY) {
            let key_track = (v.hz / 261.6).powf(0.4);
            let oct = p[CUTOFF] * 7.2 + v.fenv * 2.2;
            let fc = (90.0 * 2f32.powf(oct) * key_track).min(sr * 0.45);
            v.g = (std::f32::consts::PI * fc / sr).tan();
            v.k = damping(p[RES]);
            v.a1 = 1.0 / (1.0 + v.g * (v.g + v.k));
            v.a2 = v.g * v.a1;
            v.a3 = v.g * v.a2;
        }
        let v3 = x - v.ic2;
        let v1 = v.a1 * v.ic1 + v.a2 * v3;
        let v2 = v.ic2 + v.a2 * v.ic1 + v.a3 * v3;
        v.ic1 = 2.0 * v1 - v.ic1;
        v.ic2 = 2.0 * v2 - v.ic2;
        // drive after the filter: saturating the filtered tone adds harmonics the filter removed
        let y = tanh_approx(v2 * dg) / dg.powf(0.35);
        *o += y * v.amp;
        v.ctr = v.ctr.wrapping_add(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn render_note(p: [f32; N_PARAMS], secs: f32) -> Vec<f32> {
        let mut s = GSynth::new(48_000);
        s.set_params(p);
        s.smooth = p;
        s.key_down(Key::A);
        let mut out = vec![0.0; (secs * 48_000.0) as usize];
        for c in out.chunks_mut(64) {
            s.render(c);
        }
        out
    }

    /// High-frequency energy: RMS of the first difference over RMS.
    fn brightness(x: &[f32]) -> f32 {
        let d: f32 = x.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum();
        let e: f32 = x.iter().map(|v| v * v).sum();
        (d / e.max(1e-9)).sqrt()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt()
    }

    #[test]
    fn note_mapping_is_fourths_on_three_rows() {
        assert_eq!(key_to_note(Key::Z), Some(48));
        assert_eq!(key_to_note(Key::A), Some(53));
        assert_eq!(key_to_note(Key::Q), Some(58));
        assert_eq!(key_to_note(Key::Digit1), None);
        assert_eq!(key_to_note(Key::Space), None);
        assert_eq!(key_to_note(Key::F13), None);
    }

    #[test]
    fn every_param_audibly_changes_the_sound() {
        let at = |p: usize, v: f32| {
            let mut d = DEFAULTS;
            d[p] = v;
            render_note(d, 0.6)
        };
        // cutoff: brighter
        assert!(brightness(&at(CUTOFF, 0.9)) > 2.0 * brightness(&at(CUTOFF, 0.1)));
        // drive: much louder RMS-per-input is compressed, so check spectrum: brighter/denser
        assert!(brightness(&at(DRIVE, 1.0)) > 1.15 * brightness(&at(DRIVE, 0.0)));
        // decay: a note sounds longer (energy in the second half of 1 s)
        let tail = |v: f32| {
            let x = at(DECAY, v);
            rms(&x[x.len() / 2..])
        };
        assert!(tail(0.9) > 2.0 * tail(0.05));
        // resonance: sharper peak -> more energy at the cutoff; compare crest via rms ratio
        let res = |v: f32| {
            let mut d = DEFAULTS;
            d[CUTOFF] = 0.4;
            d[RES] = v;
            let x = render_note(d, 0.5);
            // energy in the first difference of the second difference (HF resonance emphasis)
            let dd: Vec<f32> = x.windows(3).map(|w| w[2] - 2.0 * w[1] + w[0]).collect();
            rms(&dd) / rms(&x)
        };
        assert!((res(0.95) - res(0.0)).abs() > 0.1 * res(0.0));
        // detune: beating -> amplitude envelope varies more over 50 ms windows
        let beat = |v: f32| {
            let x = at(DETUNE, v);
            let w: Vec<f32> = x[4800..].chunks(480).map(rms).collect();
            let m = w.iter().sum::<f32>() / w.len() as f32;
            w.iter().map(|a| (a - m).abs()).sum::<f32>() / w.len() as f32 / m
        };
        assert!(
            beat(0.15) > beat(0.0) + 0.02,
            "{} {}",
            beat(0.15),
            beat(0.0)
        );
        // vibrato: pitch wobble -> the autocorrelation period (A = 174.6 Hz, ~275 samples)
        // wanders from window to window
        let wander = |v: f32| {
            let mut d = DEFAULTS;
            d[VIBRATO] = v;
            d[DETUNE] = 0.0;
            d[RES] = 0.0;
            let x = render_note(d, 1.2);
            let lags: Vec<usize> = (4800..x.len() - 2400)
                .step_by(1200)
                .map(|st| {
                    let w = &x[st..st + 1600];
                    (240..320)
                        .max_by(|&a, &b| {
                            let ac = |l: usize| (0..1200).map(|i| w[i] * w[i + l]).sum::<f32>();
                            ac(a).total_cmp(&ac(b))
                        })
                        .unwrap()
                })
                .collect();
            lags.iter().max().unwrap() - lags.iter().min().unwrap()
        };
        assert!(
            wander(1.0) >= wander(0.0) + 8,
            "{} {}",
            wander(1.0),
            wander(0.0)
        );
    }

    #[test]
    fn output_independent_of_chunking_and_allocation_free() {
        let run = |block: usize| {
            let mut s = GSynth::new(48_000);
            s.key_down(Key::A);
            s.key_down(Key::E);
            let mut out = vec![0.0; 9600];
            assert_no_alloc::assert_no_alloc(|| {
                for c in out.chunks_mut(block) {
                    s.render(c);
                }
            });
            out
        };
        let a = run(64);
        assert!(a.iter().all(|v| v.is_finite()));
        assert_eq!(a, run(1000));
        assert_eq!(a, run(7));
    }

    #[test]
    fn release_frees_voices() {
        let mut s = GSynth::new(48_000);
        s.key_down(Key::A);
        let mut b = [0.0; 480];
        s.render(&mut b);
        s.key_up(Key::A);
        for _ in 0..300 {
            s.render(&mut b);
        }
        assert_eq!(s.active_voices(), 0);
    }
}
