//! Session → character-grid `Scene`. Pure: the same function draws the live
//! window and the headless PNG frames. Trackpad zones are mirrored on screen
//! in the same places (left of the pad = left of the screen, top = top).

use crate::mapping::{VARIANTS, Variant, count_pair};
use crate::session::{Mode, Session};
use crate::synth::{CUTOFF, N_PARAMS, PARAM_NAMES, describe};
use lab_gfxscene::{COLS, Cell, ROWS, Scene, put, set_dot};
use lab_input::rollover::CHORDS;
use oqo_io::Key;

/// Pad mirror rectangle in cells.
const PX: usize = 2;
const PY: usize = 5;
const PW: usize = 92;
const PH: usize = 17;

pub struct Hud {
    pub lines: Vec<String>,
}

pub fn build(s: &Session, t: f32, hud: &Hud) -> Scene {
    let mut cells = vec![Cell::default(); COLS * ROWS];
    let beat = t * 2.0;
    let mode = s.colour_mode();
    let pulse = match s.mode {
        Mode::Play => (1.0 - beat.fract()).powi(3) * 0.35,
        _ => 0.0,
    };

    // header + tabs
    let title = match s.mode {
        Mode::Play => format!(
            "oqo gesture  [{}] {}   N={}",
            VARIANTS
                .iter()
                .position(|v| *v == s.mapper.variant)
                .unwrap_or(0)
                + 1,
            s.mapper.variant.name(),
            s.mapper.variant.n_params()
        ),
        Mode::Chords => "oqo gesture  ROLLOVER / GHOSTING TEST".to_string(),
        Mode::Pressure => "oqo gesture  PRESSURE CALIBRATION".to_string(),
    };
    put(&mut cells, 2, 1, &title, 1.0);
    put(
        &mut cells,
        COLS - 26,
        1,
        &format!("gain {:.2}  tab: helpers", s.mapper.gain),
        0.5,
    );
    put(&mut cells, 2, 2, &"=".repeat(COLS - 4), 0.3);
    let mut x = 2;
    for (i, v) in VARIANTS.iter().enumerate() {
        let on = s.mode == Mode::Play && *v == s.mapper.variant;
        let label = format!("{} {}", i + 1, v.short());
        put(&mut cells, x, 3, &label, if on { 1.0 } else { 0.35 });
        x += label.len() + 3;
    }

    match s.mode {
        Mode::Play => {
            match s.mapper.variant {
                Variant::StripsRel | Variant::StripsAbs => strips(&mut cells, s),
                Variant::PadsRel => pads(&mut cells, s),
                Variant::CountPad => count_pad(&mut cells, s),
                Variant::PadPlus => pad_plus(&mut cells, s),
            }
            fingers(&mut cells, s);
            keyboard(&mut cells, s, 23, false);
        }
        Mode::Chords => chords(&mut cells, s),
        Mode::Pressure => {
            pressure(&mut cells, s);
            keyboard(&mut cells, s, 23, false);
        }
    }

    for (i, l) in hud.lines.iter().take(2).enumerate() {
        put(&mut cells, 2, 27 + i, l, 0.45);
    }
    put(
        &mut cells,
        2,
        ROWS - 1,
        "1-5 mapping  bksp reset  -/= gain  tab helpers  esc quit",
        0.3,
    );
    Scene { cells, mode, pulse }
}

// ---------- widgets ----------

/// Light dots in a cell rectangle where `f(px, py)` (dot coords relative to the
/// rect's top-left, 2 dots per cell wide, 4 tall) returns a level.
fn dots(
    cells: &mut [Cell],
    (x0, y0, w, h): (usize, usize, usize, usize),
    f: impl Fn(i32, i32) -> Option<f32>,
) {
    for py in 0..(h * 4) as i32 {
        for px in 0..(w * 2) as i32 {
            if let Some(l) = f(px, py) {
                set_dot(cells, (x0 * 2) as i32 + px, (y0 * 4) as i32 + py, l);
            }
        }
    }
}

fn bar(cells: &mut [Cell], rect: (usize, usize, usize, usize), v: f32, active: bool) {
    let (_, _, w, h) = rect;
    let top = ((1.0 - v.clamp(0.0, 1.0)) * (h * 4) as f32) as i32;
    let base = if active { 0.8 } else { 0.28 };
    dots(cells, rect, |px, py| {
        let on_edge = py >= top && py < top + 2;
        let inside = py >= top;
        // frame so the empty strip is visible
        let frame = px == 0 || px == (w * 2) as i32 - 1;
        if on_edge {
            Some(1.0)
        } else if inside && (px + py) % 2 == 0 {
            Some(base)
        } else if frame && py % 3 == 0 {
            Some(0.18)
        } else {
            None
        }
    });
}

fn xy(cells: &mut [Cell], rect: (usize, usize, usize, usize), vx: f32, vy: f32, active: bool) {
    let (_, _, w, h) = rect;
    let (bw, bh) = ((w * 2) as i32, (h * 4) as i32);
    let cx = ((vx.clamp(0.0, 1.0) * (bw - 1) as f32) as i32).clamp(3, bw - 4);
    let cy = (((1.0 - vy.clamp(0.0, 1.0)) * (bh - 1) as f32) as i32).clamp(3, bh - 4);
    let lvl = if active { 1.0 } else { 0.55 };
    dots(cells, rect, |px, py| {
        let d = (((px - cx) as f32).powi(2) + (((py - cy) as f32) * 0.75).powi(2)).sqrt();
        if d < 3.2 {
            Some(lvl)
        } else if (px == cx && py % 2 == 0) || (py == cy && px % 2 == 0) {
            Some(if active { 0.4 } else { 0.22 })
        } else if (px == 0 || px == bw - 1 || py == 0 || py == bh - 1) && (px + py) % 3 == 0 {
            Some(0.2)
        } else {
            None
        }
    });
}

fn label(cells: &mut [Cell], x: usize, y: usize, p: usize, v: f32, active: bool) {
    put(
        cells,
        x,
        y,
        &format!("{:<7}{}", PARAM_NAMES[p], describe(p, v)),
        if active { 1.0 } else { 0.55 },
    );
}

fn strips(cells: &mut [Cell], s: &Session) {
    let vals = s.mapper.values();
    let held = s.mapper.held_params();
    let w = PW / 4;
    for (i, &p) in Variant::STRIPS.iter().enumerate() {
        let x0 = PX + i * w;
        label(cells, x0 + 1, PY - 1, p, vals[p], held[p]);
        bar(cells, (x0 + 1, PY, w - 2, PH), vals[p], held[p]);
    }
}

fn pads(cells: &mut [Cell], s: &Session) {
    let vals = s.mapper.values();
    let held = s.mapper.held_params();
    let w = PW / 2;
    for (i, &(px, py)) in Variant::PADS.iter().enumerate() {
        let x0 = PX + i * w;
        put(
            cells,
            x0 + 1,
            PY - 1,
            &format!(
                "x {} {}  y {} {}",
                PARAM_NAMES[px],
                describe(px, vals[px]),
                PARAM_NAMES[py],
                describe(py, vals[py])
            ),
            if held[px] { 1.0 } else { 0.55 },
        );
        xy(cells, (x0 + 1, PY, w - 2, PH), vals[px], vals[py], held[px]);
    }
}

fn count_pad(cells: &mut [Cell], s: &Session) {
    let vals = s.mapper.values();
    let held = s.mapper.held_params();
    let w = PW / 3;
    for (i, &(px, py)) in Variant::COUNT_PAIRS.iter().enumerate() {
        let x0 = PX + i * w;
        let on = s.mapper.fingers > 0 && count_pair(s.mapper.fingers) == i;
        put(
            cells,
            x0 + 1,
            PY - 1,
            &format!("{}f x {} y {}", i + 1, PARAM_NAMES[px], PARAM_NAMES[py]),
            if on { 1.0 } else { 0.5 },
        );
        xy(cells, (x0 + 1, PY, w - 2, PH), vals[px], vals[py], held[px]);
        put(
            cells,
            x0 + 1,
            PY + PH,
            &format!("{} {}", describe(px, vals[px]), describe(py, vals[py])),
            if on { 0.9 } else { 0.4 },
        );
    }
}

fn pad_plus(cells: &mut [Cell], s: &Session) {
    let vals = s.mapper.values();
    let held = s.mapper.held_params();
    let params = s.mapper.params();
    let pw = 56;
    put(
        cells,
        PX + 1,
        PY - 1,
        &format!(
            "x CUTOFF {}  y RES {}",
            describe(CUTOFF, vals[CUTOFF]),
            describe(1, vals[1])
        ),
        if held[CUTOFF] { 1.0 } else { 0.55 },
    );
    xy(cells, (PX + 1, PY, pw - 2, PH), vals[0], vals[1], held[0]);
    let bw = (PW - pw) / 3;
    for (i, (p, name)) in [
        (3usize, "PRESS>DRIVE"),
        (2, "PINCH>DECAY"),
        (4, "TWIST>DETUNE"),
    ]
    .into_iter()
    .enumerate()
    {
        let x0 = PX + pw + i * bw;
        put(cells, x0, PY - 1, name, if held[p] { 1.0 } else { 0.5 });
        let v = if p == 3 { params[3] } else { vals[p] };
        bar(cells, (x0, PY, bw - 1, PH), v, held[p]);
        put(cells, x0, PY + PH, &describe(p, v), 0.6);
    }
}

fn fingers(cells: &mut [Cell], s: &Session) {
    let (w, h) = ((PW * 2) as f32, (PH * 4) as f32);
    for t in &s.touches {
        let cx = PX as f32 * 2.0 + t.x * w;
        let cy = PY as f32 * 4.0 + (1.0 - t.y) * h;
        let pr = (t.pressure / s.mapper.pressure_scale).clamp(0.0, 1.0);
        let r = 3.0 + pr * 4.0;
        for dy in -9..=9 {
            for dx in -9..=9 {
                let d = ((dx as f32).powi(2) + (dy as f32 * 0.75).powi(2)).sqrt();
                if (d > r - 0.9 && d < r + 0.5) || d < 1.2 {
                    set_dot(cells, (cx as i32) + dx, (cy as i32) + dy, 1.0);
                }
            }
        }
    }
}

const KEY_ROWS: [&[Key]; 4] = {
    use Key::*;
    [
        &[
            Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9, Digit0,
        ],
        &[Q, W, E, R, T, Y, U, I, O, P],
        &[A, S, D, F, G, H, J, K, L, Semicolon],
        &[Z, X, C, V, B, N, M, Comma, Period, Slash],
    ]
};

pub fn key_char(k: Key) -> char {
    use Key::*;
    match k {
        Digit0 => '0',
        Digit1 => '1',
        Digit2 => '2',
        Digit3 => '3',
        Digit4 => '4',
        Digit5 => '5',
        Digit6 => '6',
        Digit7 => '7',
        Digit8 => '8',
        Digit9 => '9',
        Semicolon => ';',
        Comma => ',',
        Period => '.',
        Slash => '/',
        k => format!("{k:?}").chars().next().unwrap_or('?'),
    }
}

/// Key grid: rows of `[Q]` (idle) / `(Q)` (held). `with_numbers` adds the number row.
fn keyboard(cells: &mut [Cell], s: &Session, y: usize, with_numbers: bool) {
    let rows = if with_numbers { 0 } else { 1 };
    for (r, row) in KEY_ROWS.iter().enumerate().skip(rows) {
        for (c, &k) in row.iter().enumerate() {
            let x = 28 + c * 4 + r.saturating_sub(1);
            let held = s.held.contains(&k);
            let ch = key_char(k);
            let txt = if held {
                format!("({ch})")
            } else {
                format!("[{ch}]")
            };
            put(cells, x, y + r - rows, &txt, if held { 1.0 } else { 0.22 });
        }
    }
    put(cells, 2, y, "NOTES", 0.5);
    put(
        cells,
        2,
        y + 1,
        &format!("fingers {}", s.touches.len()),
        0.5,
    );
}

fn chords(cells: &mut [Cell], s: &Session) {
    let r = &s.rollover;
    if r.done() {
        put(
            cells,
            2,
            5,
            "DONE. All chords tested. Report below (also printed on exit).",
            1.0,
        );
    } else {
        let c = &CHORDS[r.current];
        put(
            cells,
            2,
            5,
            &format!("chord {}/{}: {}", r.current + 1, CHORDS.len(), c.name),
            1.0,
        );
        let need: Vec<String> = c.keys.iter().map(|k| format!("{k:?}")).collect();
        put(
            cells,
            2,
            6,
            &format!(
                "hold ALL of: {}   (then release everything)",
                need.join(" ")
            ),
            0.8,
        );
        let got: Vec<String> = s.held.iter().map(|k| format!("{k:?}")).collect();
        put(cells, 2, 7, &format!("held now: {}", got.join(" ")), 0.6);
        if let Some(l) = &r.last {
            let msg = if l.ok() {
                "last: all keys registered".to_string()
            } else {
                format!("last: DROPPED {:?}", l.missing)
            };
            put(cells, 2, 8, &msg, 0.9);
        }
    }
    // keyboard with targets bracketed brighter
    for (ri, row) in KEY_ROWS.iter().enumerate() {
        for (c, &k) in row.iter().enumerate() {
            let target = !r.done() && CHORDS[r.current].keys.contains(&k);
            let held = s.held.contains(&k);
            let ch = key_char(k);
            let txt = match (held, target) {
                (true, true) => format!("({ch})"),
                (true, false) => format!("<{ch}>"),
                (false, true) => format!("{{{ch}}}"),
                (false, false) => format!("[{ch}]"),
            };
            let lvl = if held {
                1.0
            } else if target {
                0.8
            } else {
                0.2
            };
            put(cells, 28 + c * 4 + ri, 10 + ri, &txt, lvl);
        }
    }
    put(cells, 2, 10, "{X} needed  (X) held ok  <X> held extra", 0.4);
    let rep = r.report();
    let lines: Vec<&str> = rep.lines().collect();
    let start = lines.len().saturating_sub(9);
    for (i, l) in lines[start..].iter().enumerate() {
        let bad = !l.starts_with("ok");
        put(cells, 2, 15 + i, l, if bad { 1.0 } else { 0.4 });
    }
}

fn pressure(cells: &mut [Cell], s: &Session) {
    let m = &s.mapper;
    put(
        cells,
        2,
        5,
        "Press as hard as you can with one finger, a few times.",
        0.8,
    );
    put(
        cells,
        2,
        6,
        "Read MAX RAW, then restart with --pressure-scale <that number>.",
        0.5,
    );
    put(
        cells,
        2,
        7,
        &format!(
            "MAX RAW {:>7.1}      scale {:.0} (full-scale for pressure axes)",
            m.raw_pressure_max, m.pressure_scale
        ),
        1.0,
    );
    let full = (m.raw_pressure_max.max(m.pressure_scale) * 1.1).max(10.0);
    for (i, t) in s.touches.iter().take(5).enumerate() {
        let y = 10 + i * 2;
        put(
            cells,
            2,
            y,
            &format!("finger {} raw {:>6.1}", t.id, t.pressure),
            0.8,
        );
        let n = ((t.pressure / full).clamp(0.0, 1.0) * 60.0) as usize;
        put(cells, 28, y, &format!("|{:<60}|", "#".repeat(n)), 0.9);
    }
    // the scale marker
    let mx = 29 + ((m.pressure_scale / full).clamp(0.0, 1.0) * 60.0) as usize;
    put(cells, mx.min(COLS - 2), 9, "v scale", 0.5);
    dots(cells, (2, 20, 92, 2), |px, py| {
        let f = (m.raw_pressure_max / full).clamp(0.0, 1.0);
        (py > 1 && py < 6 && (px as f32) < f * 184.0).then_some(0.5)
    });
    let _ = N_PARAMS;
}

#[cfg(test)]
mod tests {
    use super::*;
    use oqo_io::{InputEvent, Nanos, Touch, TouchFrame, TouchPhase};

    fn text(sc: &Scene) -> String {
        sc.cells
            .chunks(COLS)
            .map(|r| {
                r.iter()
                    .map(|c| if c.ch == '\0' { ' ' } else { c.ch })
                    .collect::<String>()
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn dots_in(sc: &Scene, x0: usize, x1: usize) -> u32 {
        sc.cells
            .chunks(COLS)
            .skip(PY)
            .take(PH)
            .flat_map(|r| r[x0..x1].iter())
            .map(|c| c.dots.count_ones())
            .sum()
    }

    #[test]
    fn strip_fill_tracks_the_value_in_the_same_screen_region() {
        let hud = Hud { lines: vec![] };
        let mut s = Session::new(100.0);
        let mut out = vec![];
        let touch = |t: u64, x: f32, y: f32, ph| {
            InputEvent::Touch(TouchFrame {
                t: Nanos(t * 1_000_000),
                touches: vec![Touch {
                    id: 1,
                    phase: ph,
                    x,
                    y,
                    pressure: 5.0,
                    size: 1.0,
                    angle: 0.0,
                    major: 1.0,
                    minor: 1.0,
                }],
            })
        };
        let before = build(&s, 0.0, &hud);
        // drag up strip 3 (right-most, x 0.9): drive rises, the 4th screen quarter fills
        s.feed(&touch(0, 0.9, 0.2, TouchPhase::Began), &mut out);
        for i in 1..=20 {
            s.feed(
                &touch(i * 8, 0.9, 0.2 + i as f32 * 0.02, TouchPhase::Touching),
                &mut out,
            );
        }
        let after = build(&s, 0.0, &hud);
        let q = PW / 4;
        let (l0, l1) = (PX, PX + 3 * q);
        let (r0, r1) = (PX + 3 * q, PX + 4 * q);
        // left three strips unchanged apart from the finger ring; compare the right strip growth
        assert!(dots_in(&after, r0, r1) > dots_in(&before, r0, r1) + 50);
        let _ = (l0, l1);
        assert!(text(&after).contains("DRIVE"));
        assert!(text(&after).contains("STRIPS rel"));
    }

    #[test]
    fn modes_have_distinct_colour_identity() {
        let mut s = Session::new(100.0);
        let mut seen = vec![];
        let mut out = vec![];
        for k in [
            Key::Digit1,
            Key::Digit2,
            Key::Digit3,
            Key::Digit4,
            Key::Digit5,
            Key::Tab,
            Key::Tab,
        ] {
            s.feed(
                &InputEvent::Key(oqo_io::KeyEvent {
                    t: Nanos(1),
                    key: k,
                    down: true,
                }),
                &mut out,
            );
            seen.push(s.colour_mode());
        }
        assert_eq!(seen, vec![0, 1, 2, 3, 4, 5, 6]);
    }
}
