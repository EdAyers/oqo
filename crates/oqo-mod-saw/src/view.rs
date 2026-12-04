use crate::desc::TEL_VOICE0;
use crate::p;
use oqo_module::{Canvas, View, ViewCtx};

const F_LO: f32 = 30.0;
const F_HI: f32 = 16000.0;
const DB_LO: f32 = -36.0;
const DB_HI: f32 = 18.0;

/// The filter's magnitude curve in braille (it moves with the params, so with
/// modulation too), with a dot per sounding voice sitting on the curve at its
/// pitch: radius = envelope, brightness = the voice's own output level
/// (published through the module's telemetry).
pub struct SawView;

fn mag_db(f: f32, fc: f32, q: f32) -> f32 {
    let r = f / fc;
    let k = 0.55 / q;
    let m = 1.0 / ((1.0 - r * r).powi(2) + (k * r).powi(2)).sqrt();
    20.0 * m.log10()
}

fn x_of(f: f32, w: i32) -> i32 {
    (((f / F_LO).ln() / (F_HI / F_LO).ln()) * (w - 1) as f32).round() as i32
}

fn y_of(db: f32, h: i32) -> i32 {
    let u = ((db - DB_LO) / (DB_HI - DB_LO)).clamp(0.0, 1.0);
    ((1.0 - u) * (h - 1) as f32).round() as i32
}

impl View for SawView {
    fn draw(&mut self, ctx: &ViewCtx, canvas: &mut dyn Canvas) {
        let (cw, ch) = canvas.size();
        if cw < 8 || ch < 3 {
            return;
        }
        let (w, h) = (cw as i32 * 2, ch as i32 * 4);
        let fc = ctx.params[p::CUTOFF];
        let q = ctx.params[p::RES];
        for x in 0..w {
            let f = F_LO * (F_HI / F_LO).powf(x as f32 / (w - 1) as f32);
            let y = y_of(mag_db(f, fc, q), h);
            canvas.dot(x, y, 1.0);
            canvas.dot(x, y + 1, 0.6);
            // faint body under the curve
            if x % 3 == 0 {
                let mut yy = y + 4;
                while yy < h {
                    canvas.dot(x, yy, 0.16);
                    yy += 4;
                }
            }
        }
        // cutoff marker
        let cx = x_of(fc, w);
        for y in (0..h).step_by(6) {
            canvas.dot(cx, y, 0.22);
        }
        // axis labels
        for (f, s) in [(100.0, "100"), (1000.0, "1k"), (10000.0, "10k")] {
            let col = (x_of(f, w) / 2) as usize;
            canvas.text(col.min(cw.saturating_sub(s.len())), ch - 1, s, 0.4);
        }
        // one dot per sounding voice, on the curve at its pitch
        for (i, v) in ctx.host.voices.iter().enumerate() {
            if !v.active {
                continue;
            }
            let f = 440.0 * ((v.pitch - 69.0) / 12.0).exp2();
            let x = x_of(f.clamp(F_LO, F_HI), w);
            let y = y_of(mag_db(f.clamp(F_LO, F_HI), fc, q), h);
            let level = (ctx.telemetry.words[TEL_VOICE0 + i] * 3.0).clamp(0.3, 1.0);
            let r = 2.5 + v.env.clamp(0.0, 1.0) * 4.5;
            for dy in -7..=7 {
                for dx in -14..=14 {
                    let d = ((dx as f32 * 0.5).powi(2) + (dy as f32).powi(2)).sqrt();
                    if d <= r {
                        canvas.dot(x + dx, y + dy, level);
                    }
                }
            }
        }
        canvas.text(0, 0, &format!("FILTER  {:.0}Hz  Q{:.1}", fc, q), 0.55);
    }
}
