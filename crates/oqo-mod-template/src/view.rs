use crate::desc::TEL_VOICE0;
use crate::p;
use oqo_module::{Canvas, View, ViewCtx};

/// The module's stage: draws from params + telemetry + the host's voice table.
/// It may keep its own state and animate on `ctx.time`; it may not touch audio.
/// Canvas: `size()` in cells, `text(col,row,..)`, and braille `dot(x,y,..)` with
/// 2×4 dots per cell. Levels are brightness 0..=1. Must survive any canvas size.
pub struct TemplateView;

impl View for TemplateView {
    fn draw(&mut self, ctx: &ViewCtx, canvas: &mut dyn Canvas) {
        let (cw, ch) = canvas.size();
        if cw < 8 || ch < 3 {
            return;
        }
        let (w, h) = (cw as i32 * 2, ch as i32 * 4);
        canvas.text(0, 0, &format!("TIMBRE {:.2}", ctx.params[p::TIMBRE]), 0.55);
        // baseline
        for x in (0..w).step_by(2) {
            canvas.dot(x, h - 1, 0.2);
        }
        // one bar per sounding voice: x = pitch (MIDI 24..96, from the host's voice
        // table), height = the voice's own output level, which the DSP publishes as
        // telemetry word TEL_VOICE0 + voice index (see voice.rs). The host table says
        // *which* voices sound; telemetry says what your DSP is doing in them.
        for (i, v) in ctx.host.voices.iter().enumerate().filter(|(_, v)| v.active) {
            let level = (ctx.telemetry.words[TEL_VOICE0 + i] / 0.3).clamp(0.0, 1.0);
            let x = (((v.pitch - 24.0) / 72.0).clamp(0.0, 1.0) * (w - 1) as f32) as i32;
            let top = h - 1 - (level * (h - 2) as f32) as i32;
            for y in top..h {
                canvas.dot(x, y, 0.4 + 0.6 * v.env.clamp(0.0, 1.0));
            }
        }
    }
}
