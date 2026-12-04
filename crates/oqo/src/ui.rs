//! Session + telemetry → character-grid `Scene`. Pure: the live window and the
//! headless PNG frames call this same function. Layout (96×30 cells):
//!
//! ```text
//! row 1      title, page tabs, capture state
//! rows 4-12  the module's stage (its `View` draws here)
//! rows 14-22 the four strips, in the screen columns of the trackpad zones
//! rows 24-26 the key grid (held keys light up)
//! ```

use crate::host_stage;
use crate::session::{STRIPS, Session, is_env};
use oqo_engine::Snapshot;
use oqo_gfx::scene::{COLS, Cell, ROWS, Scene, put, set_dot};
use oqo_io::Key;
use oqo_module::{Canvas, Kind, ParamDesc, ParamKind, Slot, Unit, View, ViewCtx};

pub const STAGE: (usize, usize, usize, usize) = (2, 4, 92, 9);
const PX: usize = 2;
const PW: usize = 92;
const LABEL_ROW: usize = 14;
const BAR_ROW: usize = 15;
const BAR_H: usize = 8;
const VALUE_ROW: usize = 23;
const KEY_ROW: usize = 24;

/// Mode colour identity (`oqo_gfx::scene::MODES`): orange while the trackpad
/// is ours, a quiet grey-white while it is released.
const MODE_PLAY: usize = 0;
const MODE_RELEASED: usize = 2;

pub struct Hud {
    pub lines: Vec<String>,
}

/// `Canvas` over a rectangle of the scene's cells.
pub struct RegionCanvas<'a> {
    pub cells: &'a mut [Cell],
    pub x0: usize,
    pub y0: usize,
    pub w: usize,
    pub h: usize,
}

impl Canvas for RegionCanvas<'_> {
    fn size(&self) -> (usize, usize) {
        (self.w, self.h)
    }
    fn text(&mut self, col: usize, row: usize, s: &str, level: f32) {
        if row >= self.h || col >= self.w {
            return;
        }
        let room = self.w - col;
        let s: String = s.chars().take(room).collect();
        put(self.cells, self.x0 + col, self.y0 + row, &s, level);
    }
    fn dot(&mut self, x: i32, y: i32, level: f32) {
        if x < 0 || y < 0 || x >= (self.w * 2) as i32 || y >= (self.h * 4) as i32 {
            return;
        }
        set_dot(
            self.cells,
            (self.x0 * 2) as i32 + x,
            (self.y0 * 4) as i32 + y,
            level,
        );
    }
}

/// Plain value → text, from the descriptor alone (no per-module formatting code).
pub fn format_value(d: &ParamDesc, v: f32) -> String {
    if let ParamKind::Stepped { labels } = d.kind {
        return labels
            .get(v.round().max(0.0) as usize)
            .copied()
            .unwrap_or("?")
            .to_string();
    }
    match d.unit {
        Unit::Hz if v >= 1000.0 => format!("{:.1}kHz", v / 1000.0),
        Unit::Hz => format!("{v:.0}Hz"),
        Unit::Seconds if v < 1.0 => format!("{:.0}ms", v * 1000.0),
        Unit::Seconds => format!("{v:.2}s"),
        Unit::Semitones => format!("{v:+.0}st"),
        Unit::Cents => format!("{v:.0}c"),
        Unit::Db => format!("{v:.1}dB"),
        Unit::Percent => format!("{:.0}%", v * 100.0),
        Unit::Ratio => format!("{v:.1}x"),
        Unit::Beats => format!("{v:.2}b"),
        _ => match d.kind {
            ParamKind::Bipolar { .. } => format!("{v:+.2}"),
            _ => format!("{v:.2}"),
        },
    }
}

fn max_voices(s: &Session) -> usize {
    match s.desc.kind {
        Kind::Voiced { spec, .. } => spec.max_voices as usize,
        _ => 1,
    }
}

/// `time`/`dt`: the view's own clock (seconds), not audio time.
pub fn build(
    s: &Session,
    snap: &Snapshot,
    view: &mut dyn View,
    time: f64,
    dt: f32,
    hud: &Hud,
) -> Scene {
    let mut cells = vec![Cell::default(); COLS * ROWS];
    let mode = if s.captured { MODE_PLAY } else { MODE_RELEASED };

    // header
    put(&mut cells, 2, 1, &format!("oqo  {}", s.desc.name), 1.0);
    put(
        &mut cells,
        COLS - 38,
        1,
        &if s.captured {
            "trackpad ON   esc: release".to_string()
        } else {
            "trackpad OFF  esc: grab".to_string()
        },
        if s.captured { 0.6 } else { 1.0 },
    );
    put(&mut cells, 2, 2, &"=".repeat(COLS - 4), 0.3);
    let mut x = 2;
    for (i, p) in s.pages.iter().take(s.ring_len()).enumerate() {
        let on = i == s.page;
        // holding shift on ENV shows SETTINGS in its place
        let title = if on { s.page().title } else { p.title };
        let label = if on {
            format!("[{title}]")
        } else {
            title.to_string()
        };
        put(&mut cells, x, 3, &label, if on { 1.0 } else { 0.35 });
        x += label.len() + 3;
    }

    // stage: the module's own drawing
    {
        let (x0, y0, w, h) = STAGE;
        let ctx = ViewCtx {
            params: &snap.params,
            telemetry: &snap.module,
            host: &snap.host,
            time,
            dt,
        };
        let mut c = RegionCanvas {
            cells: &mut cells,
            x0,
            y0,
            w,
            h,
        };
        let page = s.page();
        if page.slot == Slot::Host {
            // ENV and SETTINGS are the same for every module: the host draws them
            if is_env(page) {
                host_stage::env_stage(&mut c, &snap.host_params, &snap.host);
            } else {
                host_stage::settings_stage(&mut c, &snap.host_params, &snap.host, max_voices(s));
            }
        } else {
            view.draw(&ctx, &mut c);
        }
    }

    // strips, in the screen columns of the trackpad zones
    let w = PW / STRIPS;
    for i in 0..STRIPS {
        let x0 = PX + i * w;
        let active = s.strip_active[i];
        match s.strip(i) {
            Some((d, norm)) => {
                put(
                    &mut cells,
                    x0 + 1,
                    LABEL_ROW,
                    d.name,
                    if active { 1.0 } else { 0.7 },
                );
                put(
                    &mut cells,
                    x0 + 1,
                    VALUE_ROW,
                    &format_value(d, d.to_plain(norm)),
                    if active { 1.0 } else { 0.55 },
                );
                bar(&mut cells, (x0 + 1, BAR_ROW, w - 2, BAR_H), d, norm, active);
            }
            None => bar_empty(&mut cells, (x0 + 1, BAR_ROW, w - 2, BAR_H)),
        }
    }
    fingers(&mut cells, s);
    keyboard(&mut cells, s);

    for (i, l) in hud.lines.iter().take(2).enumerate() {
        put(&mut cells, 2, 27 + i, l, 0.45);
    }
    put(
        &mut cells,
        2,
        ROWS - 1,
        "z a q keys  <- -> page  shift: settings  bksp reset page  esc trackpad  cmd-q quit",
        0.3,
    );
    Scene {
        cells,
        mode,
        pulse: 0.0,
    }
}

type Rect = (usize, usize, usize, usize);

fn dots(cells: &mut [Cell], (x0, y0, w, h): Rect, f: impl Fn(i32, i32) -> Option<f32>) {
    for py in 0..(h * 4) as i32 {
        for px in 0..(w * 2) as i32 {
            if let Some(l) = f(px, py) {
                set_dot(cells, (x0 * 2) as i32 + px, (y0 * 4) as i32 + py, l);
            }
        }
    }
}

/// A strip: fills from the bottom to the value (bipolar: from the centre,
/// with a centre mark). Stepped params show their zones as notches.
fn bar(cells: &mut [Cell], rect: Rect, d: &ParamDesc, v: f32, active: bool) {
    let (_, _, w, h) = rect;
    let total = (h * 4) as i32;
    let top = ((1.0 - v.clamp(0.0, 1.0)) * total as f32) as i32;
    let base = if active { 0.8 } else { 0.28 };
    let bipolar = matches!(d.kind, ParamKind::Bipolar { .. });
    let steps = match d.kind {
        ParamKind::Stepped { labels } => labels.len() as i32,
        _ => 0,
    };
    let mid = total / 2;
    dots(cells, rect, |px, py| {
        let on_edge = py >= top && py < top + 2;
        let inside = if bipolar {
            (py >= top && py < mid) || (py >= mid && py < top)
        } else {
            py >= top
        };
        let frame = px == 0 || px == (w * 2) as i32 - 1;
        let notch = steps > 1 && px < 3 && py % (total / steps).max(1) == 0;
        if on_edge {
            Some(1.0)
        } else if inside && (px + py) % 2 == 0 {
            Some(base)
        } else if (bipolar && py == mid && px % 2 == 0) || notch {
            Some(0.4)
        } else if frame && py % 3 == 0 {
            Some(0.18)
        } else {
            None
        }
    });
}

fn bar_empty(cells: &mut [Cell], rect: Rect) {
    let (_, _, w, _) = rect;
    dots(cells, rect, |px, py| {
        ((px == 0 || px == (w * 2) as i32 - 1) && py % 6 == 0).then_some(0.1)
    });
}

/// Finger rings over the strips region (the pad mirror).
fn fingers(cells: &mut [Cell], s: &Session) {
    if !s.captured {
        return;
    }
    let (w, h) = ((PW * 2) as f32, (BAR_H * 4) as f32);
    for t in &s.touches {
        let cx = PX as f32 * 2.0 + t.x * w;
        let cy = BAR_ROW as f32 * 4.0 + (1.0 - t.y) * h;
        for dy in -9..=9 {
            for dx in -9..=9 {
                let d = ((dx as f32).powi(2) + (dy as f32 * 0.75).powi(2)).sqrt();
                if (d > 3.1 && d < 4.5) || d < 1.2 {
                    set_dot(cells, (cx as i32) + dx, (cy as i32) + dy, 1.0);
                }
            }
        }
    }
}

const KEY_ROWS: [&[Key]; 3] = {
    use Key::*;
    [
        &[Q, W, E, R, T, Y, U, I, O, P],
        &[A, S, D, F, G, H, J, K, L, Semicolon],
        &[Z, X, C, V, B, N, M, Comma, Period, Slash],
    ]
};

pub fn key_char(k: Key) -> char {
    match k {
        Key::Semicolon => ';',
        Key::Comma => ',',
        Key::Period => '.',
        Key::Slash => '/',
        k => format!("{k:?}").chars().next().unwrap_or('?'),
    }
}

fn keyboard(cells: &mut [Cell], s: &Session) {
    for (r, row) in KEY_ROWS.iter().enumerate() {
        for (c, &k) in row.iter().enumerate() {
            let x = 28 + c * 4 + r;
            let held = s.held_notes.contains(&k);
            let ch = key_char(k);
            let txt = if held {
                format!("({ch})")
            } else {
                format!("[{ch}]")
            };
            put(cells, x, KEY_ROW + r, &txt, if held { 1.0 } else { 0.22 });
        }
    }
    put(cells, 2, KEY_ROW, "NOTES", 0.5);
    put(
        cells,
        2,
        KEY_ROW + 1,
        &format!("fingers {}", s.touches.len()),
        0.5,
    );
}
