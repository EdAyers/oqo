use crate::desc::SHAPES;
use crate::{p, tel, transfer};
use oqo_module::{Canvas, View, ViewCtx};

/// The transfer curve (input across, output up) at the live drive and shape, with a
/// bead at the current input peak riding on it. It moves with the params, modulation
/// included.
pub struct DriveView;

impl View for DriveView {
    fn draw(&mut self, ctx: &ViewCtx, canvas: &mut dyn Canvas) {
        let (cw, ch) = canvas.size();
        if cw < 8 || ch < 3 {
            return;
        }
        let (w, h) = (cw as i32 * 2, ch as i32 * 4);
        let g = (ctx.params[p::DRIVE] * 0.115_129_25).exp();
        let shp = (ctx.params[p::SHAPE] as usize).min(SHAPES.len() - 1);
        let mix = ctx.params[p::MIX].clamp(0.0, 1.0);
        let y_of = |v: f32| ((0.5 - v.clamp(-1.0, 1.0) * 0.5) * (h - 1) as f32).round() as i32;
        let x_of = |v: f32| ((0.5 + v.clamp(-1.0, 1.0) * 0.5) * (w - 1) as f32).round() as i32;
        // axes
        for x in (0..w).step_by(3) {
            canvas.dot(x, y_of(0.0), 0.2);
        }
        for y in (0..h).step_by(3) {
            canvas.dot(x_of(0.0), y, 0.2);
        }
        // the dry diagonal (faint) and the wet curve blended by MIX
        let mut last = None;
        for x in 0..w {
            let v = (x as f32 / (w - 1) as f32) * 2.0 - 1.0;
            canvas.dot(x, y_of(v), 0.14);
            let out = v + (transfer(shp, g, v) - v) * mix;
            let y = y_of(out);
            canvas.dot(x, y, 1.0);
            // join steep parts
            if let Some(ly) = last {
                let (a, b) = if y < ly { (y, ly) } else { (ly, y) };
                for yy in a..=b {
                    canvas.dot(x, yy, 0.8);
                }
            }
            last = Some(y);
        }
        // the input peak
        let peak = ctx.telemetry.words[tel::IN];
        if peak.is_finite() && peak > 0.001 {
            let x = x_of(peak.min(1.0));
            for dy in 0..h {
                if dy % 4 == 0 {
                    canvas.dot(x, dy, 0.5);
                }
            }
        }
        canvas.text(
            0,
            0,
            &format!(
                "{}  {:.0}dB  mix {:.0}%",
                SHAPES[shp],
                ctx.params[p::DRIVE],
                mix * 100.0
            ),
            0.55,
        );
        canvas.text(0, ch - 1, "in ->", 0.35);
    }
}
