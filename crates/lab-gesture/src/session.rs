//! The whole instrument state as a pure function of the input log: feed
//! `InputEvent`s, get audio messages out. The live control thread, the offline
//! replay and the tests all run exactly this code. Variant switches are just
//! number-key events in the log, so no extra log record type is needed.

use crate::mapping::{Mapper, VARIANTS};
use crate::synth::{N_PARAMS, key_to_note};
use lab_input::rollover::Rollover;
use oqo_io::{InputEvent, Key, Nanos, Touch, TouchPhase};

/// What the audio thread is told. Plain `Copy` data, goes through the SPSC ring.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AudioMsg {
    Key { key: Key, down: bool },
    Params([f32; N_PARAMS]),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Play,
    /// Rollover/ghosting test: keys don't sound, they are checked against chord shapes.
    Chords,
    /// Pressure calibration readout (still plays).
    Pressure,
}

#[derive(Clone)]
pub struct Session {
    pub mapper: Mapper,
    pub mode: Mode,
    /// Note keys currently held (for the display).
    pub held_notes: Vec<Key>,
    /// All keys held (chord test).
    pub held: Vec<Key>,
    pub rollover: Rollover,
    pub touches: Vec<Touch>,
    pub last_t: Nanos,
    /// Counters for the HUD.
    pub n_touch_frames: u64,
    pub n_keys: u64,
    /// Counts each time a param being moved crosses a 1/10 step (haptic detents).
    pub detents: u64,
    last_sent: Option<[f32; N_PARAMS]>,
}

impl Session {
    pub fn new(pressure_scale: f32) -> Self {
        Self {
            mapper: Mapper::new(pressure_scale),
            mode: Mode::Play,
            held_notes: Vec::new(),
            held: Vec::new(),
            rollover: Rollover::default(),
            touches: Vec::new(),
            last_t: Nanos(0),
            n_touch_frames: 0,
            n_keys: 0,
            detents: 0,
            last_sent: None,
        }
    }

    /// Index into `lab_gfxscene::MODES` for the full-screen colour identity.
    pub fn colour_mode(&self) -> usize {
        match self.mode {
            Mode::Chords => 5,
            Mode::Pressure => 6,
            Mode::Play => VARIANTS
                .iter()
                .position(|v| *v == self.mapper.variant)
                .unwrap_or(0),
        }
    }

    pub fn feed(&mut self, ev: &InputEvent, out: &mut Vec<AudioMsg>) {
        self.last_t = ev.t();
        match ev {
            InputEvent::Click(_) => {}
            InputEvent::Key(k) => {
                if k.key.is_reserved() {
                    return; // Caps Lock / F13 belong to Ed's text-completion remap
                }
                self.n_keys += 1;
                self.held.retain(|&h| h != k.key);
                if k.down {
                    self.held.push(k.key);
                }
                if self.mode == Mode::Chords {
                    self.rollover.apply(k);
                }
                if k.down && k.key == Key::Tab {
                    self.mode = match self.mode {
                        Mode::Play => Mode::Chords,
                        Mode::Chords => Mode::Pressure,
                        Mode::Pressure => Mode::Play,
                    };
                    if self.mode == Mode::Chords {
                        self.rollover = Rollover::default();
                    }
                    self.release_all(out);
                    return;
                }
                if self.mode == Mode::Chords {
                    return;
                }
                if k.down {
                    if let Some(i) = digit(k.key) {
                        self.mapper.set_variant(VARIANTS[i]);
                        self.mode = Mode::Play;
                        return self.send_params(out);
                    }
                    match k.key {
                        Key::Backspace => {
                            self.mapper.reset_values();
                            return self.send_params(out);
                        }
                        Key::Minus => self.mapper.gain = (self.mapper.gain / 1.15).max(0.2),
                        Key::Equal => self.mapper.gain = (self.mapper.gain * 1.15).min(6.0),
                        _ => {}
                    }
                }
                if key_to_note(k.key).is_some() {
                    self.held_notes.retain(|&h| h != k.key);
                    if k.down {
                        self.held_notes.push(k.key);
                    }
                    out.push(AudioMsg::Key {
                        key: k.key,
                        down: k.down,
                    });
                }
            }
            InputEvent::Touch(f) => {
                self.n_touch_frames += 1;
                self.touches = f
                    .touches
                    .iter()
                    .filter(|t| t.phase != TouchPhase::Ended)
                    .copied()
                    .collect();
                let before = self.mapper.values().map(step);
                self.mapper.feed(f);
                let after = self.mapper.values().map(step);
                self.detents += (0..N_PARAMS)
                    .filter(|&i| self.mapper.active[i] && before[i] != after[i])
                    .count() as u64;
                self.send_params(out);
            }
        }
    }

    fn send_params(&mut self, out: &mut Vec<AudioMsg>) {
        let p = self.mapper.params();
        if self.last_sent != Some(p) {
            self.last_sent = Some(p);
            out.push(AudioMsg::Params(p));
        }
    }

    fn release_all(&mut self, out: &mut Vec<AudioMsg>) {
        for key in self.held_notes.drain(..) {
            out.push(AudioMsg::Key { key, down: false });
        }
    }
}

fn step(v: f32) -> i32 {
    (v * 10.0).round() as i32
}

/// Number-row key 1..5 → variant index.
fn digit(k: Key) -> Option<usize> {
    let i = match k {
        Key::Digit1 => 0,
        Key::Digit2 => 1,
        Key::Digit3 => 2,
        Key::Digit4 => 3,
        Key::Digit5 => 4,
        _ => return None,
    };
    (i < VARIANTS.len()).then_some(i)
}

#[cfg(test)]
mod tests {
    use super::*;
    use oqo_io::KeyEvent;

    fn key(ms: u64, k: Key, down: bool) -> InputEvent {
        InputEvent::Key(KeyEvent {
            t: Nanos(ms * 1_000_000),
            key: k,
            down,
        })
    }

    #[test]
    fn reserved_keys_do_nothing() {
        let mut s = Session::new(100.0);
        let mut out = vec![];
        for k in [Key::F13, Key::CapsLock] {
            s.feed(&key(0, k, true), &mut out);
        }
        assert!(out.is_empty());
        assert!(s.held.is_empty());
        assert_eq!(s.n_keys, 0);
    }

    #[test]
    fn number_keys_switch_variants_and_notes_go_to_audio() {
        let mut s = Session::new(100.0);
        let mut out = vec![];
        s.feed(&key(0, Key::Digit3, true), &mut out);
        assert_eq!(s.mapper.variant, crate::mapping::Variant::CountPad);
        s.feed(&key(1, Key::A, true), &mut out);
        s.feed(&key(2, Key::A, false), &mut out);
        assert!(out.contains(&AudioMsg::Key {
            key: Key::A,
            down: true
        }));
        assert!(out.contains(&AudioMsg::Key {
            key: Key::A,
            down: false
        }));
        // the number row is never a note
        out.clear();
        s.feed(&key(3, Key::Digit1, true), &mut out);
        assert!(out.iter().all(|m| !matches!(m, AudioMsg::Key { .. })));
    }

    #[test]
    fn detents_count_step_crossings_of_moved_params() {
        use oqo_io::{Touch, TouchFrame};
        let mut s = Session::new(100.0);
        let mut out = vec![];
        let f = |ms: u64, y: f32, phase| {
            InputEvent::Touch(TouchFrame {
                t: Nanos(ms * 1_000_000),
                touches: vec![Touch {
                    id: 1,
                    phase,
                    x: 0.1,
                    y,
                    pressure: 5.0,
                    size: 1.0,
                    angle: 0.0,
                    major: 1.0,
                    minor: 1.0,
                }],
            })
        };
        s.feed(&f(0, 0.2, oqo_io::TouchPhase::Began), &mut out);
        assert_eq!(s.detents, 0);
        // 0.3 pad-heights x gain 1.4 = 0.42 of range: about four tenths crossed
        for i in 1..=30 {
            s.feed(
                &f(i * 8, 0.2 + i as f32 * 0.01, oqo_io::TouchPhase::Touching),
                &mut out,
            );
        }
        assert!((3..=5).contains(&s.detents), "{}", s.detents);
    }

    #[test]
    fn chord_mode_is_silent_and_tab_cycles() {
        let mut s = Session::new(100.0);
        let mut out = vec![];
        s.feed(&key(0, Key::Tab, true), &mut out);
        assert_eq!(s.mode, Mode::Chords);
        s.feed(&key(1, Key::A, true), &mut out);
        s.feed(&key(2, Key::Digit2, true), &mut out);
        assert!(out.is_empty());
        assert_eq!(s.mapper.variant, crate::mapping::Variant::StripsRel);
        s.feed(&key(3, Key::Tab, true), &mut out);
        assert_eq!(s.mode, Mode::Pressure);
        s.feed(&key(4, Key::Tab, true), &mut out);
        assert_eq!(s.mode, Mode::Play);
    }
}
