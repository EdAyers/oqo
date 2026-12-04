//! Terminal rendering of live state. Plain ANSI, no dependencies.

use crate::rollover::{CHORDS, Rollover};
use crate::summary::{Live, Summary};
use oqo_io::Key::{self, *};
use std::fmt::Write;

fn label(k: Key) -> String {
    match k {
        Backspace => "Del".into(),
        Escape => "Esc".into(),
        CapsLock => "Caps".into(),
        LeftShift | RightShift => "Shift".into(),
        LeftControl | RightControl => "Ctrl".into(),
        LeftOption | RightOption => "Opt".into(),
        LeftCommand | RightCommand => "Cmd".into(),
        Return => "Ret".into(),
        Space => "Space".into(),
        Left => "←".into(),
        Right => "→".into(),
        Up => "↑".into(),
        Down => "↓".into(),
        Grave => "`".into(),
        Minus => "-".into(),
        Equal => "=".into(),
        LeftBracket => "[".into(),
        RightBracket => "]".into(),
        Backslash => "\\".into(),
        Semicolon => ";".into(),
        Quote => "'".into(),
        Comma => ",".into(),
        Period => ".".into(),
        Slash => "/".into(),
        other => format!("{other:?}").trim_start_matches("Digit").to_string(),
    }
}

fn cell(held: &[Key], k: Key) -> String {
    let l = label(k);
    let pad = format!(" {l} ");
    if held.contains(&k) {
        format!("\x1b[7m{pad}\x1b[0m")
    } else {
        pad
    }
}

fn row(held: &[Key], indent: usize, keys: &[Key]) -> String {
    let mut s = " ".repeat(indent);
    for &k in keys {
        s += &cell(held, k);
        s.push(' ');
    }
    s
}

pub fn keyboard(held: &[Key]) -> String {
    let rows: [(usize, &[Key]); 5] = [
        (
            0,
            &[
                Grave, Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9,
                Digit0, Minus, Equal, Backspace,
            ],
        ),
        (
            2,
            &[
                Tab,
                Q,
                W,
                E,
                R,
                T,
                Y,
                U,
                I,
                O,
                P,
                LeftBracket,
                RightBracket,
                Backslash,
            ],
        ),
        (
            3,
            &[
                CapsLock, A, S, D, F, G, H, J, K, L, Semicolon, Quote, Return,
            ],
        ),
        (
            1,
            &[
                LeftShift, Z, X, C, V, B, N, M, Comma, Period, Slash, RightShift,
            ],
        ),
        (
            0,
            &[
                Fn,
                LeftControl,
                LeftOption,
                LeftCommand,
                Space,
                RightCommand,
                RightOption,
                Left,
                Up,
                Down,
                Right,
            ],
        ),
    ];
    rows.iter().map(|(i, r)| row(held, *i, r) + "\n").collect()
}

pub fn pad(live: &Live) -> String {
    const W: usize = 52;
    const H: usize = 12;
    let mut grid = vec![vec!['·'; W]; H];
    for t in &live.touches {
        let cx = ((t.x.clamp(0.0, 1.0)) * (W - 1) as f32).round() as usize;
        let cy = ((1.0 - t.y.clamp(0.0, 1.0)) * (H - 1) as f32).round() as usize;
        grid[cy][cx] = char::from_digit(t.id % 10, 10).unwrap();
    }
    let mut s = String::new();
    for r in grid {
        let _ = writeln!(s, "  {}", r.into_iter().collect::<String>());
    }
    for t in &live.touches {
        let _ = writeln!(
            s,
            "  #{:<3} x {:.3} y {:.3} pressure {:>8.3} size {:>6.3} angle {:>5.2} axes {:>5.2}x{:<5.2}",
            t.id, t.x, t.y, t.pressure, t.size, t.angle, t.major, t.minor
        );
    }
    s
}

fn recent(live: &Live) -> String {
    let mut s = String::new();
    let mut prev = None;
    for &(t, k, down) in &live.recent {
        let dt = prev.map_or(String::new(), |p: u64| {
            format!("+{:.1}ms", (t.saturating_sub(p)) as f64 / 1e6)
        });
        let _ = write!(
            s,
            " {}{}{} ",
            if down { "↓" } else { "↑" },
            label(k),
            if dt.is_empty() {
                String::new()
            } else {
                format!("({dt})")
            }
        );
        prev = Some(t);
    }
    s
}

pub fn live(live: &Live, sum: &Summary, status: &str) -> String {
    format!(
        "oqo input lab — {status}\n\n{}\n{}\n recent:{}\n\n{sum}",
        keyboard(&live.held),
        pad(live),
        recent(live)
    )
}

pub fn rollover(live: &Live, r: &Rollover, status: &str) -> String {
    let mut s = format!("oqo rollover test — {status}\n\n");
    if r.done() {
        s += "All chords done.\n\n";
        s += &r.report();
        return s;
    }
    let c = &CHORDS[r.current];
    let _ = writeln!(s, "chord {}/{}: {}", r.current + 1, CHORDS.len(), c.name);
    let _ = writeln!(
        s,
        "hold ALL of these at once, firmly, for a second, then let go:  {}",
        c.keys
            .iter()
            .map(|&k| label(k))
            .collect::<Vec<_>>()
            .join(" + ")
    );
    s += &format!("attempt {}\n\n", r.attempts + 1);
    s += &keyboard(&live.held);
    let _ = writeln!(
        s,
        "\n held now: {}   most at once: {}",
        r.held.len(),
        r.peak.len()
    );
    if let Some(l) = &r.last {
        if l.ok() && l.extra.is_empty() {
            s += " last: OK\n";
        } else {
            let _ = writeln!(s, " last: missing {:?} extra {:?}", l.missing, l.extra);
        }
    }
    s += "\nresults so far:\n";
    s += &r.report();
    s
}
