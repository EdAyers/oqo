use crate::desc::{MODELS, TEL_VOICE0};
use crate::p;
use oqo_module::{Canvas, View, ViewCtx};

/// Width of the output-level history, in view frames.
const HIST: usize = 160;

/// The stage: the model's name and family, the three macro knobs as a moving shape, and a
/// scrolling history of the loudest voice (a kick shows its thump, a pad its swell).
pub struct PlaitsView {
    hist: [f32; HIST],
    head: usize,
    last_t: f64,
}

impl PlaitsView {
    pub fn new() -> Self {
        Self {
            hist: [0.0; HIST],
            head: 0,
            last_t: 0.0,
        }
    }
}

/// Which family a strip position belongs to (for the sub-title): oscillators, FM, texture,
/// struck/physical, drums.
fn family(model: usize) -> &'static str {
    match model {
        0..=4 => "OSCILLATOR",
        5..=7 => "SIX-OP FM",
        8..=13 => "TEXTURE",
        14..=18 => "ENSEMBLE",
        19..=20 => "STRUCK STRING / MODAL",
        _ => "DRUM",
    }
}

impl View for PlaitsView {
    fn draw(&mut self, ctx: &ViewCtx, canvas: &mut dyn Canvas) {
        let (cw, ch) = canvas.size();
        if cw < 12 || ch < 4 {
            return;
        }
        let (w, h) = (cw as i32 * 2, ch as i32 * 4);
        let model = (ctx.params[p::MODEL].max(0.0) as usize).min(MODELS.len() - 1);
        let (harm, timbre, morph) = (
            ctx.params[p::HARM].clamp(0.0, 1.0),
            ctx.params[p::TIMBRE].clamp(0.0, 1.0),
            ctx.params[p::MORPH].clamp(0.0, 1.0),
        );
        canvas.text(0, 0, &format!("{:02} {}", model + 1, MODELS[model].0), 0.9);
        canvas.text(
            cw.saturating_sub(24).max(14),
            0,
            &format!("{:.60}", family(model)),
            0.4,
        );

        // history of the loudest sounding voice, one column per ~16 ms of view time
        let level = ctx
            .host
            .voices
            .iter()
            .enumerate()
            .filter(|(_, v)| v.active)
            .map(|(i, _)| ctx.telemetry.words[TEL_VOICE0 + i])
            .fold(0.0f32, f32::max);
        if ctx.time - self.last_t > 0.016 || ctx.time < self.last_t {
            self.last_t = ctx.time;
            self.head = (self.head + 1) % HIST;
            self.hist[self.head] = level;
        } else {
            self.hist[self.head] = self.hist[self.head].max(level);
        }

        // The shape: a closed curve whose lobes (HARM), fatness (TIMBRE) and twist (MORPH)
        // are the knobs, left; it breathes with the sound. Right: the level history.
        let top = 5;
        let area_h = (h - top - 2).max(8);
        let cy = top + area_h / 2;
        let rad = (area_h as f32 / 2.0 - 1.0).max(3.0);
        let cx = rad as i32 + 4;
        let lobes = 2.0 + (harm * 6.0).round();
        let live = (level / 0.25).clamp(0.0, 1.0);
        let t = ctx.time as f32;
        let depth = 0.12 + 0.28 * timbre;
        for k in 0..480 {
            let a = k as f32 / 480.0 * std::f32::consts::TAU;
            let wob = (a * lobes + morph * std::f32::consts::TAU + t * (0.4 + 2.0 * live)).sin();
            let r = rad * (0.5 + 0.12 * live + depth * wob * (0.5 + 0.5 * live));
            canvas.dot(
                cx + (a.cos() * r) as i32,
                cy + (a.sin() * r) as i32,
                0.35 + 0.65 * live,
            );
        }

        let x0 = cx + rad as i32 + 16;
        if x0 < w - 4 {
            let span = (w - 2 - x0) as usize;
            let mid = cy;
            for x in 0..span {
                let idx = (self.head + HIST - (span - 1 - x).min(HIST - 1)) % HIST;
                let a = (self.hist[idx] / 0.3).clamp(0.0, 1.0);
                let half = (a * (area_h as f32 / 2.0)) as i32;
                for dy in -half..=half {
                    canvas.dot(x0 + x as i32, mid + dy, 0.25 + 0.5 * a);
                }
                canvas.dot(x0 + x as i32, mid, 0.2);
            }
        }
    }
}
