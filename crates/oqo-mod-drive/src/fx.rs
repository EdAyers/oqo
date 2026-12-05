use crate::{p, tel};
use oqo_module::{ActionEvent, Effect, ParamBlock, ProcessCtx, Stereo, Telemetry};

/// The curve of shape `i` (0 soft, 1 hard, 2 fold) at input `v`, already multiplied by
/// the drive. Output is within `-1..=1`; below `|v| = 1` the hard clip and the fold are the
/// input itself.
pub fn shape(i: usize, v: f32) -> f32 {
    match i {
        0 => v.tanh(),
        1 => v.clamp(-1.0, 1.0),
        _ => {
            // triangle fold: reflect at +-1
            let t = 0.25 * v + 0.25;
            4.0 * (t - t.round()).abs() - 1.0
        }
    }
}

/// The level (of the bus, before the master gain) the drive keeps: a typical chord is
/// around here, so more drive then means more density, not just more level.
const REF: f32 = 0.7;

/// Gain that keeps a signal at `REF` at about `REF` whatever the drive.
fn makeup(i: usize, g: f32) -> f32 {
    match i {
        2 => 1.0,
        _ => REF / shape(i, REF * g).abs().max(0.05),
    }
}

/// The whole static curve at drive gain `g` (linear): what the effect does to one sample
/// before the tone filter. The view draws this.
pub fn transfer(i: usize, g: f32, v: f32) -> f32 {
    shape(i, v * g) * makeup(i, g)
}

/// Stereo saturator: `drive` gain, a curve, a tilt filter, dry/wet. No state between
/// samples but the two tilt filters, so the output does not depend on how the host
/// cuts blocks.
pub struct Drive {
    sr: f32,
    lp: [f32; 2],
}

impl Drive {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sr: sample_rate,
            lp: [0.0; 2],
        }
    }
}

impl Effect for Drive {
    fn process(
        &mut self,
        ctx: &ProcessCtx,
        params: &ParamBlock,
        _actions: &[ActionEvent],
        io: &mut Stereo,
        tel: &mut Telemetry,
    ) {
        let n = ctx.frames;
        let (drive, tone, mix) = (
            params.ramp(p::DRIVE),
            params.ramp(p::TONE),
            params.ramp(p::MIX),
        );
        let shp = params.index(p::SHAPE);
        // one-pole lowpass at 1.5 kHz is the pivot of the tilt
        let a = 1.0 - (-std::f32::consts::TAU * 1500.0 / self.sr).exp();
        let (mut pin, mut pout) = (0.0f32, 0.0f32);
        for i in 0..n {
            let g = (drive.at(i, n) * 0.115_129_25).exp(); // dB -> linear
            let (t, m) = (tone.at(i, n), mix.at(i, n));
            let k = makeup(shp, g);
            let io_ch = [&mut io.l[i], &mut io.r[i]];
            for (c, s) in io_ch.into_iter().enumerate() {
                let dry = *s;
                pin = pin.max(dry.abs());
                let w = shape(shp, dry * g) * k;
                self.lp[c] += (w - self.lp[c]) * a;
                let lo = self.lp[c];
                // tone < 0 trades the highs for the lows, > 0 lifts the highs
                let w = if t < 0.0 {
                    w + (lo - w) * -t
                } else {
                    w + (w - lo) * t
                };
                let y = dry + (w - dry) * m;
                // (mix 0: `dry + 0 * (..)` is the dry sample, bit for bit)
                *s = y;
                pout = pout.max(y.abs());
            }
        }
        // flush tiny filter state: a decaying tail must not end in denormals
        for v in &mut self.lp {
            if v.abs() < 1e-20 {
                *v = 0.0;
            }
        }
        tel.words[tel::IN] = pin;
        tel.words[tel::OUT] = pout;
    }

    fn reset(&mut self) {
        self.lp = [0.0; 2];
    }

    fn silent(&self) -> bool {
        // memoryless but for the tiny tilt filters: silence in is silence out
        self.lp[0].abs() < 1e-9 && self.lp[1].abs() < 1e-9
    }
}
