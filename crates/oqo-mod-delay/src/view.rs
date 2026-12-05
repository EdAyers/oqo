use crate::desc::{DIVISIONS, snap};
use crate::{p, tel};
use oqo_module::{Canvas, View, ViewCtx};

/// The echoes on a one-bar beat grid: the left echoes on the top row, the right ones below
/// (it ping-pongs), each fainter by the feedback, spaced by the delay time. Quarter notes
/// are the faint ticks, so a synced time lands on them. The first bar lights when input
/// arrives.
pub struct DelayView;

impl View for DelayView {
    fn draw(&mut self, ctx: &ViewCtx, canvas: &mut dyn Canvas) {
        let (cw, ch) = canvas.size();
        if cw < 8 || ch < 3 {
            return;
        }
        let (w, h) = (cw as i32 * 2, ch as i32 * 4);
        let beats = ctx.params[p::TIME].clamp(0.05, 4.0);
        let (locked, idx) = snap(beats);
        let beats = locked;
        let fb = ctx.params[p::FEEDBK].clamp(0.0, 0.95);
        let mix = ctx.params[p::MIX].clamp(0.0, 1.0);
        let x_of = |b: f32| (b / 4.0 * (w - 1) as f32).round() as i32;
        let (top, bot) = (6, h - 6);
        let mid = (top + bot) / 2;
        // beat grid: quarter notes, the bar line stronger (below the title row)
        for q in 0..=4 {
            let x = x_of(q as f32).min(w - 1);
            for y in (top..h - 4).step_by(if q % 4 == 0 { 2 } else { 4 }) {
                canvas.dot(x, y, if q % 4 == 0 { 0.3 } else { 0.18 });
            }
        }
        // the dry hit at the start, then the echoes: left ones rise from the middle line
        // up, right ones hang from it down; height and brightness = how loud the echo is
        let input = (ctx.telemetry.words[tel::IN] * 4.0).clamp(0.0, 1.0);
        for y in top..=bot {
            canvas.dot(0, y, 0.5 + 0.5 * input);
            canvas.dot(1, y, 0.5 + 0.5 * input);
        }
        let mut level = (mix * 1.4).clamp(0.12, 1.0);
        for k in 1..=40 {
            let x = x_of(beats * k as f32);
            if x >= w - 2 || level < 0.03 {
                break;
            }
            let hgt = ((0.3 + 0.7 * level.sqrt()) * (mid - top - 1) as f32) as i32;
            let (a, b) = if k % 2 == 1 {
                (mid - 1 - hgt, mid - 1)
            } else {
                (mid + 1, mid + 1 + hgt)
            };
            let br = 0.35 + 0.65 * level;
            for y in a..=b {
                canvas.dot(x, y, br);
                canvas.dot(x + 1, y, br);
            }
            level *= fb;
        }
        let name = idx.map_or("free".to_string(), |i| DIVISIONS[i].1.to_string());
        canvas.text(
            0,
            0,
            &format!(
                "{}  {:.0}ms @ {:.0}bpm   feedback {:.0}%",
                name,
                ctx.telemetry.words[tel::SECONDS] * 1000.0,
                ctx.host.tempo_bpm,
                fb * 100.0
            ),
            0.55,
        );
        for q in 0..4usize {
            let col = (x_of(q as f32) / 2) as usize;
            canvas.text(
                col.min(cw.saturating_sub(1)),
                ch - 1,
                &format!("{}", q + 1),
                0.35,
            );
        }
    }
}
