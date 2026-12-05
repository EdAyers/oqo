//! A deterministic synthetic session: the checked-in fixture
//! (`tests/fixtures/session.jsonl`, regenerate with `oqo synth <out>`) and a
//! demo for headless runs. Keys on the grid, strip drags on every page, page
//! turns, an Esc release/grab with touches in between, a reserved key.

use oqo_io::{InputEvent, Key, KeyEvent, LogWriter, Nanos, Touch, TouchFrame, TouchPhase};

pub const T0: u64 = 1_000_000_000_000;
const FRAME_MS: f64 = 8.0;

fn ns(ms: f64) -> Nanos {
    Nanos(T0 + (ms * 1e6) as u64)
}

pub fn finger(id: u32, phase: TouchPhase, x: f32, y: f32) -> Touch {
    Touch {
        id,
        phase,
        x,
        y,
        pressure: 10.0,
        size: 0.3,
        angle: std::f32::consts::FRAC_PI_2,
        major: 7.5,
        minor: 6.8,
    }
}

/// Where on the pad (`x`, `y`) the module picker's card for `id` is (`None` = EMPTY), for
/// `slot` with every registered module. Tests aim a finger by module id with this, never by
/// a hard-coded position, so registering another module never moves what they mean.
pub fn card_xy(slot: oqo_module::Slot, id: Option<&str>) -> (f32, f32) {
    let entries = crate::session::slot_entries(slot);
    let i = entries
        .iter()
        .position(|e| e.map(|e| e.desc.id) == id)
        .unwrap_or_else(|| panic!("no card {id:?} in the {slot:?} picker"));
    let (cols, rows) = crate::picker::grid(entries.len());
    let (c, r) = (i % cols, i / cols);
    (
        (c as f32 + 0.5) / cols as f32,
        1.0 - (r as f32 + 0.5) / rows as f32,
    )
}

/// The `x` of [`card_xy`].
pub fn card_x(slot: oqo_module::Slot, id: Option<&str>) -> f32 {
    card_xy(slot, id).0
}

#[derive(Default)]
pub struct Builder {
    pub evs: Vec<InputEvent>,
}

impl Builder {
    pub fn key(&mut self, ms: f64, key: Key, down: bool) {
        self.evs.push(InputEvent::Key(KeyEvent {
            t: ns(ms),
            key,
            down,
        }));
    }

    /// The trackpad click, down at `ms` and up `hold_ms` later.
    pub fn click(&mut self, ms: f64, hold_ms: f64) {
        for (t, down) in [(ms, true), (ms + hold_ms, false)] {
            self.evs
                .push(InputEvent::Click(oqo_io::ClickEvent { t: ns(t), down }));
        }
    }

    pub fn tap(&mut self, ms: f64, key: Key, hold_ms: f64) {
        self.key(ms, key, true);
        self.key(ms + hold_ms, key, false);
    }

    /// One finger following `way` = `(ms after start, x, y)` waypoints (linear between them,
    /// a frame every 8 ms), then lifting: a hover path for the module picker.
    pub fn path(&mut self, ms: f64, id: u32, way: &[(f64, f32, f32)]) {
        let last = way.last().map_or(0.0, |w| w.0);
        let n = (last / FRAME_MS).round() as usize;
        let at = |t: f64| -> (f32, f32) {
            let k = way.iter().position(|w| w.0 >= t).unwrap_or(way.len() - 1);
            if k == 0 {
                return (way[0].1, way[0].2);
            }
            let (a, b) = (way[k - 1], way[k]);
            let u = ((t - a.0) / (b.0 - a.0).max(1e-9)).clamp(0.0, 1.0) as f32;
            (a.1 + (b.1 - a.1) * u, a.2 + (b.2 - a.2) * u)
        };
        for i in 0..=n {
            let t = i as f64 * FRAME_MS;
            let (x, y) = at(t);
            let phase = if i == 0 {
                TouchPhase::Began
            } else {
                TouchPhase::Touching
            };
            self.evs.push(InputEvent::Touch(TouchFrame {
                t: ns(ms + t),
                touches: vec![finger(id, phase, x, y)],
            }));
        }
        let end = ms + n as f64 * FRAME_MS + FRAME_MS;
        let (x, y) = at(last);
        for touches in [vec![finger(id, TouchPhase::Ended, x, y)], vec![]] {
            self.evs.push(InputEvent::Touch(TouchFrame {
                t: ns(end),
                touches,
            }));
        }
    }

    /// Fingers `(id, x, y)` moving linearly from `a` to `b`, then lifting.
    pub fn drag(&mut self, ms: f64, dur_ms: f64, a: &[(u32, f32, f32)], b: &[(u32, f32, f32)]) {
        let n = (dur_ms / FRAME_MS).round().max(1.0) as usize;
        for i in 0..=n {
            let u = i as f32 / n as f32;
            let phase = if i == 0 {
                TouchPhase::Began
            } else {
                TouchPhase::Touching
            };
            let touches = a
                .iter()
                .zip(b)
                .map(|(a, b)| finger(a.0, phase, a.1 + (b.1 - a.1) * u, a.2 + (b.2 - a.2) * u))
                .collect();
            self.evs.push(InputEvent::Touch(TouchFrame {
                t: ns(ms + i as f64 * FRAME_MS),
                touches,
            }));
        }
        let end = ms + n as f64 * FRAME_MS + FRAME_MS;
        let touches = b
            .iter()
            .map(|b| finger(b.0, TouchPhase::Ended, b.1, b.2))
            .collect();
        self.evs.push(InputEvent::Touch(TouchFrame {
            t: ns(end),
            touches,
        }));
        self.evs.push(InputEvent::Touch(TouchFrame {
            t: ns(end),
            touches: vec![],
        }));
    }
}

/// ~10.5 s. Strips are the four quarters of the pad (x 0.1 / 0.35 / 0.6 / 0.85).
pub fn events() -> Vec<InputEvent> {
    let mut b = Builder::default();
    // single notes up the first row, a fourth apart
    b.tap(0.0, Key::Z, 350.0);
    b.tap(500.0, Key::A, 350.0);
    b.tap(1000.0, Key::Q, 350.0);
    // a held chord while CUTOFF sweeps up and RES is set
    b.key(1500.0, Key::Z, true);
    b.key(1500.0, Key::D, true);
    b.key(1520.0, Key::C, true);
    b.drag(1700.0, 1400.0, &[(1, 0.1, 0.12)], &[(1, 0.1, 0.9)]);
    b.drag(3200.0, 500.0, &[(2, 0.35, 0.2)], &[(2, 0.35, 0.7)]);
    b.key(3900.0, Key::Z, false);
    b.key(3900.0, Key::D, false);
    b.key(3920.0, Key::C, false);
    // still the one SOUND page: DETUNE (strip 4), SWEEP (strip 3)
    b.key(4300.0, Key::E, true);
    b.drag(4400.0, 700.0, &[(3, 0.85, 0.1)], &[(3, 0.85, 0.9)]);
    b.drag(5200.0, 700.0, &[(4, 0.6, 0.05)], &[(4, 0.6, 0.8)]);
    b.key(6000.0, Key::E, false);
    // page 4 = ENV: ATTACK DECAY SUSTAIN RELEASE
    b.key(6100.0, Key::Digit4, true);
    b.key(6180.0, Key::Digit4, false);
    b.drag(6300.0, 500.0, &[(5, 0.35, 0.2)], &[(5, 0.35, 0.6)]);
    b.drag(6900.0, 500.0, &[(6, 0.85, 0.1)], &[(6, 0.85, 0.7)]);
    b.tap(7000.0, Key::S, 600.0);
    // F13 is never bound; Esc releases the trackpad: a drag now does nothing
    b.tap(7700.0, Key::F13, 50.0);
    b.key(7800.0, Key::Escape, true);
    b.key(7850.0, Key::Escape, false);
    b.drag(7900.0, 400.0, &[(7, 0.1, 0.1)], &[(7, 0.1, 0.9)]);
    b.key(8400.0, Key::Escape, true);
    b.key(8450.0, Key::Escape, false);
    // a modifier note, then back to the first page; backspace resets it
    b.key(8500.0, Key::LeftControl, true);
    b.tap(8550.0, Key::K, 400.0);
    b.key(8990.0, Key::LeftControl, false);
    b.key(9100.0, Key::Digit3, true);
    b.key(9150.0, Key::Digit3, false);
    b.tap(9400.0, Key::Z, 500.0);
    b.tap(10000.0, Key::Backspace, 30.0);
    b.evs.sort_by_key(|e| e.t().0);
    b.evs
}

/// The sequencer session (~9.3 s), for a track with `--shape chord --play arp`
/// on the saw: hold a key (a chord arpeggiated in key at 120 BPM), turn to the
/// CHORD page (1) and set SIZE (triad), to ARP (2) and set RATE, play a chord, LATCH it with
/// Space and let go of the key, go to SONG (0) and change the tempo
/// mid-arp, unlatch, then a ctrl-modified key (7th, sus4 on top of the strips).
pub fn seq_events() -> Vec<InputEvent> {
    let mut b = Builder::default();
    b.key(100.0, Key::Z, true);
    b.key(2100.0, Key::Z, false);
    // page 1 = the shape sequencer (CHORD), 2 = the play sequencer (ARP)
    b.tap(2200.0, Key::Digit1, 30.0);
    b.drag(2500.0, 300.0, &[(1, 0.1, 0.1)], &[(1, 0.1, 0.35)]); // TYPE: dyad, then TRIAD
    b.tap(3000.0, Key::Digit2, 30.0);
    b.drag(3200.0, 300.0, &[(2, 0.1, 0.1)], &[(2, 0.1, 0.3)]); // RATE -> 1/8
    b.key(3600.0, Key::Z, true);
    b.click(4000.0, 60.0); // LATCH on
    b.key(5600.0, Key::Z, false); // latched: the arp keeps going
    // 4 = ENV (shift+4 would show SETTINGS), then 0 = SONG
    b.tap(6450.0, Key::Digit4, 30.0);
    b.tap(6520.0, Key::Digit0, 30.0);
    b.drag(6900.0, 300.0, &[(3, 0.1, 0.1)], &[(3, 0.1, 0.5)]); // TEMPO -> ~140
    // back to the ARP page: unlatch
    b.tap(7300.0, Key::Digit2, 30.0);
    b.click(7500.0, 60.0);
    // a ctrl-modified key: a 7th chord on top of whatever the strips say
    b.key(8000.0, Key::LeftControl, true);
    b.key(8050.0, Key::X, true);
    b.key(9250.0, Key::X, false);
    b.key(9300.0, Key::LeftControl, false);
    b.evs.sort_by_key(|e| e.t().0);
    b.evs
}

/// The wobble-bass session (~8 s), for a track with the default modulators (`lfo` x3)
/// on the saw: hold 7 and touch CUTOFF (LFO 1 aims there and the screen lands on its
/// ROUTING), set DEPTH, go to the LFO's page and set RATE to 4 Hz (it snaps to the 1/8 detent at 120 BPM), raise
/// ENV SUSTAIN, play a held bass note; mid-note hold 8 and touch RES (LFO 2 joins, a free
/// 2 Hz wobble on the resonance) while LFO 1 keeps wobbling the cutoff.
pub fn mod_events() -> Vec<InputEvent> {
    let mut b = Builder::default();
    // hold 7 + touch strip 0 (CUTOFF): LFO 1 -> CUTOFF; ROUTING shows
    b.key(100.0, Key::Digit7, true);
    b.drag(200.0, 150.0, &[(1, 0.1, 0.5)], &[(1, 0.1, 0.5)]);
    b.key(500.0, Key::Digit7, false);
    // DEPTH (strip 1) to +0.5
    b.drag(700.0, 150.0, &[(2, 0.35, 0.72)], &[(2, 0.35, 0.72)]);
    // the LFO's WAVE page: RATE (strip 1), log 0.05..20 Hz: 4 Hz is 0.7316 along it, inside
    // the 1/8 detent at 120 BPM (which locks it to the clock)
    b.tap(1100.0, Key::Digit7, 30.0);
    b.drag(
        1300.0,
        150.0,
        &[(3, 0.1, 0.06 + 0.88 * 0.7316)],
        &[(3, 0.1, 0.06 + 0.88 * 0.7316)],
    );
    // ENV: SUSTAIN (strip 2) full, so the held note does not die away
    b.tap(1700.0, Key::Digit4, 30.0);
    b.drag(1900.0, 150.0, &[(4, 0.6, 0.95)], &[(4, 0.6, 0.95)]);
    // the bass note
    b.key(2300.0, Key::Z, true);
    // back to the SOUND page, hold 2 and touch RES (strip 1): LFO 2 joins
    b.tap(3200.0, Key::Digit3, 30.0);
    b.key(4400.0, Key::Digit8, true);
    b.drag(4500.0, 150.0, &[(5, 0.35, 0.5)], &[(5, 0.35, 0.5)]);
    b.key(4800.0, Key::Digit8, false);
    b.key(7000.0, Key::Z, false);
    b.evs.sort_by_key(|e| e.t().0);
    b.evs
}

pub fn to_jsonl(evs: &[InputEvent]) -> Vec<u8> {
    let mut w = LogWriter::new(Vec::new()).unwrap();
    for e in evs {
        w.write(e).unwrap();
    }
    w.into_inner()
}
