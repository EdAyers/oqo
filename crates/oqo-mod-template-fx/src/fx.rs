use crate::{p, tel};
use oqo_module::{
    ActionEvent, Canvas, Effect, ParamBlock, ProcessCtx, Stereo, Telemetry, View, ViewCtx,
};

/// One effect instance. The host calls `process` once per sub-block of 1..=64 frames
/// (any length: loop over `ctx.frames`, advance all state per sample) on the signal in
/// `io`, in place. State is plain fields; allocate in `create`, never here.
pub struct TplFx {
    sr: f32,
    lp: [f32; 2],
}

impl TplFx {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sr: sample_rate,
            lp: [0.0; 2],
        }
    }
}

impl Effect for TplFx {
    fn process(
        &mut self,
        ctx: &ProcessCtx,
        params: &ParamBlock,
        _actions: &[ActionEvent],
        io: &mut Stereo,
        tel: &mut Telemetry,
    ) {
        let n = ctx.frames;
        // Params arrive as plain values. Read them per frame with `ramp(i).at(k, n)`: the
        // host's line over the cell, identical however it cuts the blocks (`get(i)` is the
        // end value, only for slow decisions: using it for anything audible fails `chunks`).
        let (cutoff, mix) = (params.ramp(p::CUTOFF), params.ramp(p::MIX));
        let mut peak = 0.0f32;
        for k in 0..n {
            let a = 1.0 - (-std::f32::consts::TAU * cutoff.at(k, n) / self.sr).exp();
            let m = mix.at(k, n);
            for (c, s) in [&mut io.l[k], &mut io.r[k]].into_iter().enumerate() {
                let dry = *s;
                self.lp[c] += (dry - self.lp[c]) * a;
                // dry/wet as `dry + (wet - dry) * mix`: at mix 0 this is the dry sample, bit for bit
                *s = dry + (self.lp[c] - dry) * m;
                peak = peak.max(s.abs());
            }
        }
        // a decaying tail must not end in denormals (they are slow on some CPUs)
        for v in &mut self.lp {
            if v.abs() < 1e-20 {
                *v = 0.0;
            }
        }
        // Telemetry: latest value wins; events are counters, never queues.
        tel.words[tel::OUT] = peak;
    }

    /// Forget everything (transport stop). Real-time safe.
    fn reset(&mut self) {
        self.lp = [0.0; 2];
    }

    /// True when the effect holds nothing audible: silent input would give silent output.
    /// The host may then skip `process`. A tail (delay, reverb) is only silent once it has
    /// played out. Default (not overridden) is false: always processed.
    fn silent(&self) -> bool {
        self.lp[0].abs() < 1e-9 && self.lp[1].abs() < 1e-9
    }
}

/// The module's stage: draws from params + telemetry. It may keep its own state and
/// animate on `ctx.time`; it may not touch audio. Canvas: `size()` in cells, `text(col,
/// row, ..)`, braille `dot(x, y, ..)` with 2x4 dots per cell. Levels are brightness
/// 0..=1. Must survive any canvas size.
pub struct TplFxView;

impl View for TplFxView {
    fn draw(&mut self, ctx: &ViewCtx, canvas: &mut dyn Canvas) {
        let (cw, ch) = canvas.size();
        if cw < 8 || ch < 3 {
            return;
        }
        let (w, h) = (cw as i32 * 2, ch as i32 * 4);
        let fc = ctx.params[p::CUTOFF].max(1.0);
        let mix = ctx.params[p::MIX].clamp(0.0, 1.0);
        // the magnitude response of the one-pole lowpass, 30 Hz to 16 kHz across
        for x in 0..w {
            let f = 30.0 * (16_000.0f32 / 30.0).powf(x as f32 / (w - 1) as f32);
            let wet = 1.0 / (1.0 + (f / fc).powi(2)).sqrt();
            let m = 1.0 + (wet - 1.0) * mix;
            let y = ((1.0 - m.clamp(0.0, 1.0)) * (h - 6) as f32) as i32 + 4;
            canvas.dot(x, y, 1.0);
        }
        // a bar at the output level
        let level = (ctx.telemetry.words[tel::OUT] * 2.0).clamp(0.0, 1.0);
        for y in 0..(level * (h - 1) as f32) as i32 {
            canvas.dot(0, h - 1 - y, 0.6);
        }
        canvas.text(0, 0, &format!("{fc:.0}Hz  mix {:.0}%", mix * 100.0), 0.55);
    }
}
