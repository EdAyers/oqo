use crate::desc::{DIVS, SHAPES};
use crate::{p, shape, tel};
use oqo_module::{Canvas, View, ViewCtx};

/// The last few cycles of the wave scrolling past a "now" marker at the right edge,
/// as it is being played: the shape, SKEW and PHASE are the module's own function
/// (`shape`), the random values come from the telemetry history, so the picture is a
/// pure function of params + telemetry + tempo (no history of its own to lose).
pub struct LfoView;

impl View for LfoView {
    fn draw(&mut self, ctx: &ViewCtx, canvas: &mut dyn Canvas) {
        let (cw, ch) = canvas.size();
        if cw < 16 || ch < 3 {
            return;
        }
        let (w, h) = (cw as i32 * 2, ch as i32 * 4);
        let par = |i: usize| ctx.params.get(i).copied().unwrap_or(0.0);
        let sh = (par(p::SHAPE) as usize).min(SHAPES.len() - 1);
        let skew = par(p::SKEW);
        // the telemetry says what is in effect: the locked division (and its Hz at the
        // current tempo) or the free RATE
        let div = ctx.telemetry.words[tel::DIV] as usize;
        let cps = if ctx.telemetry.words[tel::HZ] > 0.0 {
            ctx.telemetry.words[tel::HZ]
        } else {
            par(p::RATE)
        }
        .max(1e-3);
        let span = (3.0 / cps).clamp(0.4, 12.0); // seconds shown: about three cycles
        let w_now = ctx.telemetry.words[tel::PHASE];
        let hist = &ctx.telemetry.words[tel::HIST..tel::HIST + tel::HIST_LEN];
        let (top, bot) = (3, h - 10);
        let mid = (top + bot) / 2;
        let amp = (bot - top) as f32 / 2.0;
        // zero line and the ends of the range
        for x in (0..w).step_by(4) {
            canvas.dot(x, mid, 0.18);
        }
        for x in (0..w).step_by(8) {
            canvas.dot(x, top, 0.1);
            canvas.dot(x, bot, 0.1);
        }
        let y_of = |v: f32| mid - (v.clamp(-1.0, 1.0) * amp).round() as i32;
        let mut prev: Option<i32> = None;
        for x in 0..w - 6 {
            // time since the dot at x: 0 at the "now" marker
            let ago = (w - 7 - x) as f32 / (w - 7) as f32 * span;
            let u = w_now - cps * ago;
            let back = (-u.floor()).max(0.0) as usize;
            let v = shape(
                sh,
                u,
                skew,
                hist[(back + 1).min(tel::HIST_LEN - 1)],
                hist[back.min(tel::HIST_LEN - 1)],
            );
            let y = y_of(v);
            let age = 1.0 - 0.6 * (ago / span);
            // join with the previous column so steps and edges are drawn, not dotted
            let from = prev.unwrap_or(y);
            let (a, b) = (from.min(y), from.max(y));
            for yy in a..=b {
                canvas.dot(x, yy, age);
            }
            canvas.dot(x, y + 1, age * 0.5);
            prev = Some(y);
        }
        // now: a marker at the right edge on the live value
        let now_y = y_of(ctx.telemetry.words[tel::VALUE]);
        for y in top..=bot {
            if y % 3 == 0 {
                canvas.dot(w - 6, y, 0.3);
            }
        }
        for dy in -3..=3i32 {
            for dx in -3..=1i32 {
                if dx * dx + dy * dy <= 10 {
                    canvas.dot(w - 4 + dx, now_y + dy, 1.0);
                }
            }
        }
        let rate = if div == 0 {
            format!("{:.2}Hz", cps)
        } else {
            format!("{} = {:.2}Hz", DIVS[(div - 1).min(DIVS.len() - 1)], cps)
        };
        canvas.text(
            0,
            ch - 1,
            &format!(
                "{}  {rate}  skew {:+.2}  phase {:.0}deg   value {:+.2}",
                SHAPES[sh],
                skew,
                par(p::PHASE),
                ctx.telemetry.words[tel::VALUE]
            ),
            0.55,
        );
    }
}
