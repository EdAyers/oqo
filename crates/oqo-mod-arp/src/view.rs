use crate::{p, tel};
use oqo_module::{Canvas, View, ViewCtx};

/// The pool as a row of discs (x = position in the pattern, y = pitch), the
/// playhead as a ring that jumps to each step and a trail behind it: you see
/// the pattern before you hear the next note. LATCH lights a frame.
#[derive(Default)]
pub struct ArpView {
    seen: f32,
    flash: f32,
    trail: [f32; 16],
}

impl View for ArpView {
    fn draw(&mut self, ctx: &ViewCtx, canvas: &mut dyn Canvas) {
        let (cw, ch) = canvas.size();
        if cw < 24 || ch < 5 {
            return;
        }
        let w = &ctx.telemetry.words;
        let m = (w[tel::POOL_LEN] as usize).min(crate::seq::MAX_POOL);
        if w[tel::STEPS] != self.seen {
            self.seen = w[tel::STEPS];
            self.flash = 1.0;
            let head = (w[tel::PLAYHEAD] as usize).min(15);
            self.trail[head] = 1.0;
        }
        self.flash = (self.flash - ctx.dt * 6.0).max(0.0);
        for t in &mut self.trail {
            *t = (*t - ctx.dt * 1.6).max(0.0);
        }
        let rate = crate::desc::RATES[(ctx.params[p::RATE] as usize).min(5)];
        let pat = crate::desc::PATTERNS[(ctx.params[p::PATTERN] as usize).min(3)];
        let latched = w[tel::LATCHED] > 0.0;
        canvas.text(
            0,
            0,
            &format!(
                "ARP {rate}  {pat}  x{}  gate {:.0}%{}",
                ctx.params[p::OCTS] as usize + 1,
                ctx.params[p::GATE] * 100.0,
                if latched { "  LATCH" } else { "" }
            ),
            if latched { 1.0 } else { 0.55 },
        );
        let (dw, dh) = (cw as i32 * 2, ch as i32 * 4);
        if latched {
            for x in (0..dw).step_by(3) {
                canvas.dot(x, dh - 1, 0.5);
            }
        }
        if m == 0 {
            canvas.text(cw / 2 - 8.min(cw / 2), ch / 2, "hold a key: arp", 0.4);
            return;
        }
        let lo = (0..m).map(|i| w[tel::POOL + i] as i32).min().unwrap_or(0);
        let hi = (0..m).map(|i| w[tel::POOL + i] as i32).max().unwrap_or(0);
        let head = w[tel::PLAYHEAD] as usize;
        let step_x = (dw - 16) / m as i32;
        for i in 0..m {
            let d = w[tel::POOL + i] as i32;
            let x = 8 + i as i32 * step_x + step_x / 2;
            let u = if hi > lo {
                (d - lo) as f32 / (hi - lo) as f32
            } else {
                0.5
            };
            let y = 12 + ((1.0 - u) * (dh - 28) as f32) as i32;
            let lit = i == head;
            let sounding = w[tel::SOUNDING] > 0.0;
            let level = 0.5 + 0.5 * self.trail[i.min(15)];
            let r = if lit { 4.2 } else { 2.6 };
            for dy in -5..=5i32 {
                for dx in -10..=10i32 {
                    let rr = ((dx as f32 * 0.5).powi(2) + (dy as f32).powi(2)).sqrt();
                    if rr <= r && (lit || rr > r - 1.6 || self.trail[i.min(15)] > 0.3) {
                        canvas.dot(
                            x + dx,
                            y + dy,
                            if lit && sounding {
                                1.0
                            } else if lit {
                                0.7
                            } else {
                                level
                            },
                        );
                    }
                }
            }
            if lit {
                for dy in -8..=8i32 {
                    for dx in -14..=14i32 {
                        let rr = ((dx as f32 * 0.5).powi(2) + (dy as f32).powi(2)).sqrt();
                        if (6.8..7.6).contains(&rr) {
                            canvas.dot(x + dx, y + dy, 0.7);
                        }
                    }
                }
            }
        }
    }
}
