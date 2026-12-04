//! The character-grid scene: pure data, no rendering. The app builds a `Scene`
//! per frame; the window and the headless PNG path render the same one.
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
