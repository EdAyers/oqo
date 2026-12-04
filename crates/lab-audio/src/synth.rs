//! Tiny polyphonic synth: sine + saw, linear attack, exponential release.
//! Shared by the live callback and the offline renderer. `render` never
//! allocates or locks: fixed voice array, no Vec growth.

use oqo_io::Key;

const VOICES: usize = 8;
const ATTACK_S: f32 = 0.002;
const RELEASE_S: f32 = 0.060;
const GAIN: f32 = 0.15;

/// Key → MIDI note. Fourths layout on the four character rows: bottom row
/// (Z..) starts at C2, each row up is +5 semitones, each key right +1.
pub fn key_to_note(key: Key) -> Option<u8> {
    let (row, col) = key.grid_position()?;
    Some(36 + col + 5 * (3 - row))
}

pub fn note_to_hz(note: u8) -> f32 {
    440.0 * 2f32.powf((note as f32 - 69.0) / 12.0)
}

#[derive(Clone, Copy)]
struct Voice {
    key: Option<Key>,
    note: u8,
    phase: f32,
    inc: f32,
    env: f32,
    releasing: bool,
    age: u64,
}

const IDLE: Voice = Voice {
    key: None,
    note: 0,
    phase: 0.0,
    inc: 0.0,
    env: 0.0,
    releasing: false,
    age: 0,
};

pub struct Synth {
    voices: [Voice; VOICES],
    sr: f32,
    attack_inc: f32,
    release_mul: f32,
    clock: u64,
}

impl Synth {
    pub fn new(sample_rate: u32) -> Self {
        let sr = sample_rate as f32;
        Self {
            voices: [IDLE; VOICES],
            sr,
            attack_inc: 1.0 / (ATTACK_S * sr),
            // -60 dB over RELEASE_S
            release_mul: 0.001f32.powf(1.0 / (RELEASE_S * sr)),
            clock: 0,
        }
    }

    pub fn key_down(&mut self, key: Key) {
        let Some(note) = key_to_note(key) else { return };
        self.clock += 1;
        // Retrigger same key, else free voice, else steal the oldest.
        let idx = self
            .voices
            .iter()
            .position(|v| v.key == Some(key))
            .or_else(|| {
                self.voices
                    .iter()
                    .position(|v| v.env == 0.0 && v.key.is_none())
            })
            .unwrap_or_else(|| (0..VOICES).min_by_key(|&i| self.voices[i].age).unwrap_or(0));
        self.voices[idx] = Voice {
            key: Some(key),
            note,
            phase: 0.0,
            inc: note_to_hz(note) / self.sr,
            env: 0.0,
            releasing: false,
            age: self.clock,
        };
    }

    pub fn key_up(&mut self, key: Key) {
        for v in &mut self.voices {
            if v.key == Some(key) {
                v.releasing = true;
            }
        }
    }

    /// Add (not overwrite) mono samples into `out`.
    pub fn render(&mut self, out: &mut [f32]) {
        for v in &mut self.voices {
            if v.key.is_none() {
                continue;
            }
            for s in out.iter_mut() {
                if v.releasing {
                    v.env *= self.release_mul;
                    if v.env < 1e-4 {
                        *v = IDLE;
                        break;
                    }
                } else if v.env < 1.0 {
                    v.env = (v.env + self.attack_inc).min(1.0);
                }
                let sine = (v.phase * std::f32::consts::TAU).sin();
                let saw = 2.0 * v.phase - 1.0;
                *s += (0.7 * sine + 0.3 * saw) * v.env * GAIN;
                v.phase += v.inc;
                if v.phase >= 1.0 {
                    v.phase -= 1.0;
                }
            }
        }
    }

    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.key.is_some()).count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn note_mapping() {
        assert_eq!(key_to_note(Key::Z), Some(36));
        assert_eq!(key_to_note(Key::A), Some(41));
        assert_eq!(key_to_note(Key::Space), None);
        assert!((note_to_hz(69) - 440.0).abs() < 1e-3);
    }

    #[test]
    fn render_does_not_allocate() {
        // The test binary installs assert_no_alloc's allocator (see main.rs).
        let mut s = Synth::new(48_000);
        let mut buf = [0.0f32; 64];
        assert_no_alloc::assert_no_alloc(|| {
            for k in [
                Key::A,
                Key::S,
                Key::D,
                Key::F,
                Key::G,
                Key::H,
                Key::J,
                Key::K,
                Key::L,
                Key::Q,
            ] {
                s.key_down(k);
                s.render(&mut buf);
            }
            s.key_up(Key::A);
            for _ in 0..2000 {
                s.render(&mut buf);
            }
        });
        assert!(buf.iter().all(|x| x.is_finite()));
    }

    #[test]
    fn release_frees_voice() {
        let mut s = Synth::new(48_000);
        let mut buf = [0.0f32; 480];
        s.key_down(Key::A);
        s.render(&mut buf);
        s.key_up(Key::A);
        for _ in 0..20 {
            s.render(&mut buf);
        }
        assert_eq!(s.active_voices(), 0);
    }
}
