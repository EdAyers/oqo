use crate::desc::{RATIOS, TEL_VOICE0};
use crate::p;
use oqo_module::{Canvas, View, ViewCtx};
use std::f32::consts::TAU;

/// Stage: the patch's own waveform scrolling across (it really is the FM
/// equation from the params); each sounding voice is a dot at its pitch that
/// wobbles in proportion to its live modulation index.
pub struct FmView;

impl View for FmView {
    fn draw(&mut self, ctx: &ViewCtx, canvas: &mut dyn Canvas) {
        let (cw, ch) = canvas.size();
        if cw < 12 || ch < 3 {
            return;
        }
        let (w, h) = (cw as i32 * 2, ch as i32 * 4);
        let ratio = RATIOS[(ctx.params[p::RATIO].max(0.0) as usize).min(RATIOS.len() - 1)];
        let index = ctx.params[p::INDEX];
        let fb = ctx.params[p::FBACK];
        canvas.text(
            0,
            0,
            &format!(
                "RATIO {ratio}  INDEX {index:.1}  FBACK {fb:.2}  SNAP {:.2}",
                ctx.params[p::SNAP]
            ),
            0.55,
        );
        // live index: loudest voice's telemetry, else the param
        let mut live = index;
        let mut any = false;
        for (i, v) in ctx.host.voices.iter().enumerate() {
            if v.active {
                let t = ctx.telemetry.words[TEL_VOICE0 + i];
                live = if any { live.max(t) } else { t };
                any = true;
            }
        }
        let mid = h / 2 + 1;
        let amp = (h as f32 / 2.0 - 3.0).max(1.0);
        let scroll = ctx.time as f32 * 0.5;
        let level = if any { 0.9 } else { 0.3 };
        let mut prev = 0.0f32;
        let mut last: Option<i32> = None;
        for x in 0..w {
            let ph = x as f32 / w as f32 * 1.5 - scroll;
            let m = (ph * ratio * TAU + 2.5 * fb * prev).sin();
            prev = 0.5 * (prev + m);
            let y = (ph * TAU + live * m).sin();
            let py = mid - (y * amp) as i32;
            let py = py.clamp(0, h - 1);
            let from = last.unwrap_or(py);
            for yy in from.min(py)..=from.max(py) {
                canvas.dot(x, yy, level);
            }
            last = Some(py);
        }
        for v in ctx.host.voices.iter().filter(|v| v.active) {
            let x = (((v.pitch - 24.0) / 72.0).clamp(0.0, 1.0) * (w - 1) as f32) as i32;
            let wob = (ctx.time as f32 * 9.0 + v.pitch).sin() * live.min(8.0) * 0.5;
            let y = (h - 3 - (v.env.clamp(0.0, 1.0) * 6.0) as i32 + wob as i32).clamp(0, h - 1);
            for d in 0..2 {
                canvas.dot(x + d, y, 1.0);
                canvas.dot(x + d, y + 1, 1.0);
            }
        }
    }
}
