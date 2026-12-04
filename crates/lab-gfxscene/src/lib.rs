//! Shared demo scene for the graphics-stack spike. Pure data, no rendering:
//! every candidate renders the same `Scene` so the comparison is fair.
//!
//! The scene is a character grid. Each cell has a glyph, a colour intensity,
//! and a braille dot mask (2x4 sub-cell dots, bit layout = unicode braille).
//! Renderers draw the dots themselves (as discs) so they don't depend on the
//! font having braille glyphs.

pub const COLS: usize = 96;
pub const ROWS: usize = 30;

/// Colour identity per mode (number keys 1-5; 6+ are used by the gesture lab's helper modes).
pub const MODES: [(&str, [f32; 3]); 7] = [
    ("SYNTH", [1.0, 0.45, 0.1]),
    ("DRUM", [0.2, 0.9, 1.0]),
    ("TAPE", [0.9, 0.9, 0.85]),
    ("MIX", [0.4, 1.0, 0.4]),
    ("FX", [1.0, 0.2, 0.7]),
    ("CHORDS", [1.0, 0.85, 0.15]),
    ("PRESSURE", [0.55, 0.5, 1.0]),
];

#[derive(Clone, Copy, Default)]
pub struct Cell {
    pub ch: char,
    /// 0..1 brightness of the glyph.
    pub glyph: f32,
    /// Braille dot mask; bit n set = dot n lit. Dots are numbered like unicode:
    /// bit0..2 = left col rows 0..2, bit3..5 = right col rows 0..2, bit6 = left row 3, bit7 = right row 3.
    pub dots: u8,
    /// 0..1 brightness of dots.
    pub dot_level: f32,
}

pub struct Scene {
    pub cells: Vec<Cell>,
    pub mode: usize,
    /// 0..1 beat pulse envelope (edge glow).
    pub pulse: f32,
}

/// (dx, dy) of dot `bit` within a cell, dx in 0..2, dy in 0..4.
pub fn dot_pos(bit: usize) -> (usize, usize) {
    match bit {
        0..=2 => (0, bit),
        3..=5 => (1, bit - 3),
        6 => (0, 3),
        _ => (1, 3),
    }
}

pub const BPM: f32 = 120.0;

pub fn put(cells: &mut [Cell], x: usize, y: usize, s: &str, level: f32) {
    for (i, ch) in s.chars().enumerate() {
        if x + i < COLS && y < ROWS {
            let c = &mut cells[y * COLS + x + i];
            c.ch = ch;
            c.glyph = level;
        }
    }
}

pub fn set_dot(cells: &mut [Cell], px: i32, py: i32, level: f32) {
    if px < 0 || py < 0 {
        return;
    }
    let (cx, cy) = (px as usize / 2, py as usize / 4);
    if cx >= COLS || cy >= ROWS {
        return;
    }
    let (dx, dy) = (px as usize % 2, py as usize % 4);
    let bit = match (dx, dy) {
        (0, 3) => 6,
        (1, 3) => 7,
        (0, r) => r,
        (_, r) => 3 + r,
    };
    let c = &mut cells[cy * COLS + cx];
    c.dots |= 1 << bit;
    c.dot_level = c.dot_level.max(level);
}

/// Build the scene for time `t` seconds and mode index `mode`.
pub fn build(t: f32, mode: usize) -> Scene {
    let mut cells = vec![Cell::default(); COLS * ROWS];
    let beat = t * BPM / 60.0;
    let pulse = (1.0 - beat.fract()).powi(3);
    let (name, _) = MODES[mode];

    // Header
    put(
        &mut cells,
        2,
        1,
        &format!("oqo  [{}] {}", mode + 1, name),
        1.0,
    );
    put(&mut cells, 2, 2, &"=".repeat(COLS - 4), 0.35);
    put(
        &mut cells,
        COLS - 20,
        1,
        &format!("{BPM:.0} BPM  beat {:>2}", (beat as u32 % 16) + 1),
        0.7,
    );

    // Parameter rows (left column): four params, OP-1 style.
    for (i, label) in ["FILTER", "RES", "ENV", "DRIVE"].iter().enumerate() {
        let v = 0.5 + 0.5 * (t * (0.7 + i as f32 * 0.3) + i as f32).sin();
        let filled = (v * 12.0) as usize;
        let bar: String = (0..12)
            .map(|k| if k < filled { '#' } else { '.' })
            .collect();
        put(&mut cells, 2, 5 + i * 2, label, 0.6);
        put(&mut cells, 10, 5 + i * 2, &bar, 0.5 + 0.5 * v);
        put(
            &mut cells,
            23,
            5 + i * 2,
            &format!("{:>3}", (v * 100.0) as u32),
            0.9,
        );
    }

    // Step sequencer (right column): 16 steps, playhead follows beat.
    put(&mut cells, 40, 4, "STEPS", 0.6);
    for s in 0..16usize {
        let on = (s * 7 + mode * 3) % 5 < 2;
        let head = s == (beat as usize) % 16;
        let (ch, lv) = match (on, head) {
            (true, true) => ('@', 1.0),
            (true, false) => ('o', 0.7),
            (false, true) => ('*', 0.9),
            (false, false) => ('.', 0.3),
        };
        put(
            &mut cells,
            40 + (s % 8) * 4,
            6 + (s / 8) * 2,
            &ch.to_string(),
            lv,
        );
    }

    // Braille waveform (full width, rows 14..=21): sum of sines, scrolling.
    let (w, h) = (COLS as i32 * 2, 8 * 4);
    let (oy, mid) = (14 * 4, h / 2);
    for x in 4..w - 4 {
        let u = x as f32 / w as f32 * std::f32::consts::TAU * 3.0 - t * 4.0;
        let env = 0.55 + 0.35 * (t * 1.3).sin();
        let v = (u.sin() * 0.6 + (u * 2.01 + t).sin() * 0.3 * (mode as f32 + 1.0) / 3.0) * env;
        let y = oy + mid - (v * (mid as f32 - 1.5)) as i32;
        set_dot(&mut cells, x, y, 1.0);
        set_dot(&mut cells, x, y + 1, 0.55);
    }
    // Braille blob (orbiting disc) in lower area, rows 23..=28.
    let (bx, by) = (
        COLS as f32 + (t * 0.9).sin() * 50.0,
        (23 * 4 + 12) as f32 + (t * 1.7).cos() * 6.0,
    );
    let r = 9.0 + 3.0 * pulse;
    for py in (by - r - 1.0) as i32..=(by + r + 1.0) as i32 {
        for px in (bx - r * 2.0 - 1.0) as i32..=(bx + r * 2.0 + 1.0) as i32 {
            let d = (((px as f32 - bx) / 2.0).powi(2) + (py as f32 - by).powi(2)).sqrt();
            if d < r {
                set_dot(&mut cells, px, py, 0.4 + 0.6 * (1.0 - d / r));
            }
        }
    }
    put(&mut cells, 2, ROWS - 2, "1-5 mode   esc quit", 0.4);

    Scene { cells, mode, pulse }
}
