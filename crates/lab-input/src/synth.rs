//! A small deterministic input log: two fingers and a chord. Used as the
//! checked-in replay fixture and as a demo for `replay`.

use oqo_io::{InputEvent, Key, KeyEvent, Nanos, Touch, TouchFrame, TouchPhase};

fn touch(id: u32, phase: TouchPhase, x: f32, y: f32, pressure: f32) -> Touch {
    Touch {
        id,
        phase,
        x,
        y,
        pressure,
        size: 1.0,
        angle: 0.5,
        major: 9.0,
        minor: 7.0,
    }
}

pub fn events() -> Vec<InputEvent> {
    let ms = |m: u64| Nanos(1_000_000_000 + m * 1_000_000);
    let mut out = Vec::new();
    // Finger 1 drags left→right over 10 frames at ~125 Hz (8 ms); finger 2 joins mid-way.
    for i in 0..10u64 {
        let phase = if i == 0 {
            TouchPhase::Began
        } else {
            TouchPhase::Touching
        };
        let mut touches = vec![touch(
            1,
            phase,
            0.1 + 0.08 * i as f32,
            0.5,
            0.2 + 0.05 * i as f32,
        )];
        if i >= 5 {
            let p2 = if i == 5 {
                TouchPhase::Began
            } else {
                TouchPhase::Touching
            };
            touches.push(touch(2, p2, 0.9, 0.2, 0.4));
        }
        out.push(InputEvent::Touch(TouchFrame {
            t: ms(i * 8),
            touches,
        }));
    }
    let end = vec![
        touch(1, TouchPhase::Ended, 0.82, 0.5, 0.65),
        touch(2, TouchPhase::Ended, 0.9, 0.2, 0.4),
    ];
    out.push(InputEvent::Touch(TouchFrame {
        t: ms(80),
        touches: end,
    }));
    out.push(InputEvent::Touch(TouchFrame {
        t: ms(80),
        touches: vec![],
    }));
    // Chord A S D F (target of rollover chord 0), then release.
    let key = |m, key, down| {
        InputEvent::Key(KeyEvent {
            t: ms(m),
            key,
            down,
        })
    };
    for (i, k) in [Key::A, Key::S, Key::D, Key::F].into_iter().enumerate() {
        out.push(key(100 + i as u64 * 5, k, true));
    }
    for (i, k) in [Key::A, Key::S, Key::D, Key::F].into_iter().enumerate() {
        out.push(key(300 + i as u64 * 5, k, false));
    }
    // Caps Lock remapped to F13 on Ed's Mac: an unmapped keycode, after the chord.
    out.push(key(400, Key::Other(105), true));
    out.push(key(410, Key::Other(105), false));
    out
}
