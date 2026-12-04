//! A deterministic synthetic session (keys + touches across all five
//! mappings). It is the checked-in fixture (`tests/fixtures/session.jsonl`,
//! regenerate with `lab-gesture synth <out>`) and a fallback demo.

use oqo_io::{InputEvent, Key, KeyEvent, Nanos, Touch, TouchFrame, TouchPhase};

pub const T0: u64 = 1_000_000_000_000;
const FRAME_MS: f64 = 8.0;

pub struct Builder {
    pub evs: Vec<InputEvent>,
}

fn ns(ms: f64) -> Nanos {
    Nanos(T0 + (ms * 1e6) as u64)
}

pub fn finger(id: u32, phase: TouchPhase, x: f32, y: f32, pressure: f32) -> Touch {
    Touch {
        id,
        phase,
        x,
        y,
        pressure,
        size: 0.3,
        angle: std::f32::consts::FRAC_PI_2,
        major: 7.5,
        minor: 6.8,
    }
}

impl Builder {
    pub fn key(&mut self, ms: f64, key: Key, down: bool) {
        self.evs.push(InputEvent::Key(KeyEvent {
            t: ns(ms),
            key,
            down,
        }));
    }

    pub fn tap(&mut self, ms: f64, key: Key, hold_ms: f64) {
        self.key(ms, key, true);
        self.key(ms + hold_ms, key, false);
    }

    /// Fingers moving linearly from `a` to `b` over `dur_ms` at the device frame rate.
    /// Each finger is `(id, x, y, pressure)`.
    pub fn drag(
        &mut self,
        ms: f64,
        dur_ms: f64,
        a: &[(u32, f32, f32, f32)],
        b: &[(u32, f32, f32, f32)],
    ) {
        let n = (dur_ms / FRAME_MS).round().max(1.0) as usize;
        for i in 0..=n {
            let u = i as f32 / n as f32;
            let touches = a
                .iter()
                .zip(b)
                .map(|(a, b)| {
                    let phase = if i == 0 {
                        TouchPhase::Began
                    } else {
                        TouchPhase::Touching
                    };
                    finger(
                        a.0,
                        phase,
                        a.1 + (b.1 - a.1) * u,
                        a.2 + (b.2 - a.2) * u,
                        a.3 + (b.3 - a.3) * u,
                    )
                })
                .collect();
            self.evs.push(InputEvent::Touch(TouchFrame {
                t: ns(ms + i as f64 * FRAME_MS),
                touches,
            }));
        }
    }

    /// Fingers lift: an Ended frame then the empty frame.
    pub fn lift(&mut self, ms: f64, at: &[(u32, f32, f32, f32)]) {
        let touches = at
            .iter()
            .map(|a| finger(a.0, TouchPhase::Ended, a.1, a.2, a.3))
            .collect();
        self.evs
            .push(InputEvent::Touch(TouchFrame { t: ns(ms), touches }));
        self.evs.push(InputEvent::Touch(TouchFrame {
            t: ns(ms),
            touches: vec![],
        }));
    }
}

/// ~9 s of play. Times (ms): variant 1 at 0, 2 at 2000, 3 at 4000, 4 at 6000, 5 at 7500.
pub fn events() -> Vec<InputEvent> {
    let mut b = Builder { evs: vec![] };
    // 1: strips rel. Hold A; drag cutoff strip (x .1) down, then decay strip (x .62) up.
    b.key(0.0, Key::Digit1, true);
    b.key(40.0, Key::Digit1, false);
    b.key(100.0, Key::A, true);
    b.drag(300.0, 600.0, &[(1, 0.1, 0.6, 8.0)], &[(1, 0.1, 0.35, 8.0)]);
    b.lift(910.0, &[(1, 0.1, 0.35, 8.0)]);
    b.drag(
        1000.0,
        400.0,
        &[(2, 0.62, 0.3, 8.0)],
        &[(2, 0.62, 0.5, 8.0)],
    );
    b.lift(1410.0, &[(2, 0.62, 0.5, 8.0)]);
    b.key(1800.0, Key::A, false);
    // 2: pads rel. Right pad: x -> decay, y -> drive; E on the grid.
    b.key(2000.0, Key::Digit2, true);
    b.key(2040.0, Key::Digit2, false);
    b.key(2100.0, Key::E, true);
    b.drag(2200.0, 800.0, &[(3, 0.7, 0.3, 8.0)], &[(3, 0.85, 0.7, 8.0)]);
    b.lift(3010.0, &[(3, 0.85, 0.7, 8.0)]);
    b.key(3500.0, Key::E, false);
    // 3: count pad. One finger (cutoff/res), then two (decay/drive).
    b.key(4000.0, Key::Digit3, true);
    b.key(4040.0, Key::Digit3, false);
    b.key(4100.0, Key::D, true);
    b.drag(4200.0, 500.0, &[(4, 0.4, 0.3, 8.0)], &[(4, 0.6, 0.6, 8.0)]);
    b.drag(
        4900.0,
        600.0,
        &[(4, 0.6, 0.6, 8.0), (5, 0.7, 0.6, 8.0)],
        &[(4, 0.6, 0.3, 8.0), (5, 0.7, 0.3, 8.0)],
    );
    b.lift(5510.0, &[(4, 0.6, 0.3, 8.0), (5, 0.7, 0.3, 8.0)]);
    b.key(5800.0, Key::D, false);
    // 4: strips abs. Finger lands high on strip 0 and jumps the cutoff.
    b.key(6000.0, Key::Digit4, true);
    b.key(6040.0, Key::Digit4, false);
    b.key(6100.0, Key::Z, true);
    b.drag(6200.0, 800.0, &[(6, 0.1, 0.9, 8.0)], &[(6, 0.1, 0.15, 8.0)]);
    b.lift(7010.0, &[(6, 0.1, 0.15, 8.0)]);
    b.key(7300.0, Key::Z, false);
    // 5: pad + pressure / pinch / twist.
    b.key(7500.0, Key::Digit5, true);
    b.key(7540.0, Key::Digit5, false);
    b.key(7600.0, Key::S, true);
    b.drag(7700.0, 400.0, &[(7, 0.5, 0.5, 5.0)], &[(7, 0.5, 0.5, 60.0)]);
    b.lift(8110.0, &[(7, 0.5, 0.5, 60.0)]);
    b.drag(
        8200.0,
        600.0,
        &[(8, 0.4, 0.5, 8.0), (9, 0.6, 0.5, 8.0)],
        &[(8, 0.45, 0.4, 8.0), (9, 0.55, 0.6, 8.0)],
    );
    b.lift(8810.0, &[(8, 0.45, 0.4, 8.0), (9, 0.55, 0.6, 8.0)]);
    b.key(9000.0, Key::S, false);
    b.evs
}

pub fn to_jsonl(evs: &[InputEvent]) -> Vec<u8> {
    let mut w = oqo_io::LogWriter::new(Vec::new()).unwrap();
    for e in evs {
        w.write(e).unwrap();
    }
    w.into_inner()
}
