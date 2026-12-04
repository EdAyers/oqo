use crate::{p, tel};
use oqo_module::{Canvas, View, ViewCtx};

/// The latest chord as a stack of discs on a degree ladder: x = degree, so the
/// shape you play (a triad, a 9th, an inversion, an open voicing) is the shape
/// you see. Lit while a key holds it, dim after. A new chord flashes.
#[derive(Default)]
pub struct ChordView {
    seen: f32,
    flash: f32,
}

impl View for ChordView {
    fn draw(&mut self, ctx: &ViewCtx, canvas: &mut dyn Canvas) {
        let (cw, ch) = canvas.size();
        if cw < 24 || ch < 5 {
            return;
        }
        let w = &ctx.telemetry.words;
        if w[tel::CHORDS] != self.seen {
            self.seen = w[tel::CHORDS];
            self.flash = 1.0;
        }
        self.flash = (self.flash - ctx.dt * 3.0).max(0.0);
        let held = w[tel::HELD] > 0.0;
        let base = if held { 0.8 } else { 0.5 } + 0.2 * self.flash;
        let (dw, dh) = (cw as i32 * 2, ch as i32 * 4);
        let n = (w[tel::COUNT] as usize).min(crate::seq::MAX_NOTES);

        let name = |i: usize, labels: &[&str]| {
            labels[(ctx.params[i] as usize).min(labels.len() - 1)].to_string()
        };
        canvas.text(
            0,
            0,
            &format!(
                "CHORD {}  SUS {}  INV {}  {}",
                name(p::SIZE, &crate::desc::SIZES),
                name(p::SUS, &crate::desc::SUS),
                name(p::INV, &crate::desc::INV),
                name(p::VOICING, &crate::desc::VOICING)
            ),
            0.55,
        );
        // degree ladder: one tick per degree, the window follows the chord
        let lo = (0..n)
            .map(|i| w[tel::DEGREES + i] as i32)
            .min()
            .unwrap_or(0)
            - 3;
        let span = 20;
        let x_of = |d: i32| 6 + (d - lo) * (dw - 12) / span;
        let base_y = dh - 6;
        for d in lo..=lo + span {
            let x = x_of(d);
            canvas.dot(x, base_y, 0.25);
            canvas.dot(x, base_y + 1, 0.25);
            if d % 7 == 0 {
                canvas.dot(x, base_y + 2, 0.4);
                canvas.dot(x, base_y + 3, 0.4);
            }
        }
        if n == 0 {
            canvas.text(cw / 2 - 8.min(cw / 2), ch / 2, "play a key: a chord", 0.4);
            return;
        }
        // the chord: a disc per note, rising with the stack
        for i in 0..n {
            let d = w[tel::DEGREES + i] as i32;
            let x = x_of(d);
            let y = base_y - 6 - (i as i32) * ((dh - 18) / 6);
            for dy in -4..=4i32 {
                for dx in -8..=8i32 {
                    if ((dx as f32 * 0.5).powi(2) + (dy as f32).powi(2)).sqrt() <= 3.6 {
                        canvas.dot(x + dx, y + dy, base);
                    }
                }
            }
            for yy in (y + 5)..base_y {
                if yy % 3 == 0 {
                    canvas.dot(x, yy, 0.2);
                }
            }
        }
        let strum = ctx.params[p::STRUM];
        if strum > 0.0005 {
            canvas.text(
                0,
                ch - 1,
                &format!("strum {:.0}ms over the chord", strum * 1000.0),
                0.4,
            );
        }
    }
}
