use crate::{p, reduction_db, tel};
use oqo_module::{Canvas, View, ViewCtx};

const LO: f32 = -48.0;

/// The compressor's transfer curve (level in across, level out up, in dB), the diagonal
/// it bends away from, and a bead at the live level; a gain-reduction bar on the right.
pub struct GlueView;

impl View for GlueView {
    fn draw(&mut self, ctx: &ViewCtx, canvas: &mut dyn Canvas) {
        let (cw, ch) = canvas.size();
        if cw < 12 || ch < 3 {
            return;
        }
        let (w, h) = (cw as i32 * 2, ch as i32 * 4);
        let (th, ra, mk) = (
            ctx.params[p::THRESH],
            ctx.params[p::RATIO],
            ctx.params[p::MAKEUP],
        );
        let side = 8; // dots reserved for the reduction bar
        let pw = w - side - 2;
        let x_of = |db: f32| (((db - LO) / -LO).clamp(0.0, 1.0) * (pw - 1) as f32).round() as i32;
        let y_of =
            |db: f32| ((1.0 - ((db - LO) / -LO).clamp(0.0, 1.0)) * (h - 1) as f32).round() as i32;
        for x in (0..pw).step_by(2) {
            let db = LO + x as f32 / (pw - 1) as f32 * -LO;
            canvas.dot(x, y_of(db), 0.16);
            let out = db - reduction_db(db, th, ra) + mk;
            canvas.dot(x, y_of(out), 1.0);
            canvas.dot(x, y_of(out) + 1, 0.6);
        }
        for y in (0..h).step_by(4) {
            canvas.dot(x_of(th), y, 0.22);
        }
        // the live level on its curve
        let lvl = ctx.telemetry.words[tel::LEVEL];
        if lvl.is_finite() && lvl > LO {
            let (x, y) = (x_of(lvl), y_of(lvl - reduction_db(lvl, th, ra) + mk));
            for dy in -3..=3 {
                for dx in -3..=3 {
                    if dx * dx + dy * dy <= 9 {
                        canvas.dot(x + dx, y + dy, 1.0);
                    }
                }
            }
        }
        // gain reduction: a bar hanging from the top, 12 dB full scale
        let gr = ctx.telemetry.words[tel::REDUCTION];
        if gr.is_finite() {
            let len = ((gr / 12.0).clamp(0.0, 1.0) * (h - 1) as f32) as i32;
            for y in 0..len {
                for x in 0..side {
                    canvas.dot(w - side + x, y, 0.8);
                }
            }
        }
        canvas.text(
            0,
            0,
            &format!(
                "{:.0}dB  {:.1}:1  makeup {:.0}dB  GR {:.1}dB",
                th,
                ra,
                mk,
                gr.max(0.0)
            ),
            0.55,
        );
        canvas.text(0, ch - 1, "level in ->", 0.35);
    }
}
