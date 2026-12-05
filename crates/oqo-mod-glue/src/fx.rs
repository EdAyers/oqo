use crate::{p, tel};
use oqo_module::{ActionEvent, Effect, ParamBlock, ProcessCtx, Stereo, Telemetry};

const ATTACK_S: f32 = 0.010;
const KNEE_DB: f32 = 6.0;

/// Gain reduction in dB (>= 0) for a detector level, with a soft knee.
pub fn reduction_db(level_db: f32, thresh_db: f32, ratio: f32) -> f32 {
    let over = level_db - thresh_db;
    let slope = 1.0 - 1.0 / ratio.max(1.0);
    if over <= -0.5 * KNEE_DB {
        0.0
    } else if over >= 0.5 * KNEE_DB {
        over * slope
    } else {
        let x = over + 0.5 * KNEE_DB;
        slope * x * x / (2.0 * KNEE_DB)
    }
}

/// Peak-detecting, stereo-linked compressor. The envelope runs per sample, so the output
/// is the same whatever the block cuts.
pub struct Glue {
    sr: f32,
    env: f32,
}

impl Glue {
    pub fn new(sample_rate: f32) -> Self {
        Self {
            sr: sample_rate,
            env: 0.0,
        }
    }
}

impl Effect for Glue {
    fn process(
        &mut self,
        ctx: &ProcessCtx,
        params: &ParamBlock,
        _actions: &[ActionEvent],
        io: &mut Stereo,
        tel: &mut Telemetry,
    ) {
        let n = ctx.frames;
        let (th, ra, rel, mk) = (
            params.ramp(p::THRESH),
            params.ramp(p::RATIO),
            params.ramp(p::RELEASE),
            params.ramp(p::MAKEUP),
        );
        let att = 1.0 - (-1.0 / (ATTACK_S * self.sr)).exp();
        let (mut gr_max, mut out_peak) = (0.0f32, 0.0f32);
        for i in 0..n {
            let (l, r) = (io.l[i], io.r[i]);
            let x = l.abs().max(r.abs());
            let rl = 1.0 - (-1.0 / (rel.at(i, n) * self.sr)).exp();
            self.env += (x - self.env) * if x > self.env { att } else { rl };
            let gr = if self.env > 1e-5 {
                reduction_db(20.0 * self.env.log10(), th.at(i, n), ra.at(i, n))
            } else {
                0.0
            };
            gr_max = gr_max.max(gr);
            let g = ((mk.at(i, n) - gr) * 0.115_129_25).exp();
            io.l[i] = l * g;
            io.r[i] = r * g;
            out_peak = out_peak.max((l * g).abs().max((r * g).abs()));
        }
        if self.env < 1e-20 {
            self.env = 0.0;
        }
        tel.words[tel::REDUCTION] = gr_max;
        tel.words[tel::LEVEL] = 20.0 * self.env.max(1e-6).log10();
        tel.words[tel::OUT] = out_peak;
    }

    fn reset(&mut self) {
        self.env = 0.0;
    }

    fn silent(&self) -> bool {
        self.env < 1e-5
    }
}
