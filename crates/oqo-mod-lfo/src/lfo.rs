use crate::desc::SYNC_BEATS;
use crate::{p, tel};
use oqo_module::{
    ActionEvent, ActionPhase, Modulator, NoteEvent, ParamBlock, ProcessCtx, Stereo, Telemetry,
};

/// One cycle's value at position `w` (`0..1`): `a` is the previous random value, `b` the
/// current one (S&H holds `b`, SMOOTH glides `a` to `b`). SKEW moves the cycle's midpoint
/// (`c = 0.5 + 0.45 skew`): the first part is stretched to half a cycle, the rest too.
/// Shared by the DSP and the view, so the drawn wave is the one that modulates.
pub fn shape(shape: usize, w: f32, skew: f32, a: f32, b: f32) -> f32 {
    if shape == 4 {
        return b;
    }
    let c = 0.5 + 0.45 * skew.clamp(-1.0, 1.0);
    let w = w.rem_euclid(1.0);
    let w = if w < c {
        0.5 * w / c
    } else {
        0.5 + 0.5 * (w - c) / (1.0 - c)
    };
    match shape {
        0 => (w * std::f32::consts::TAU).sin(),
        1 => {
            if w < 0.25 {
                4.0 * w
            } else if w < 0.75 {
                2.0 - 4.0 * w
            } else {
                4.0 * w - 4.0
            }
        }
        2 => 2.0 * w - 1.0,
        3 => {
            if w < 0.5 {
                1.0
            } else {
                -1.0
            }
        }
        _ => a + (b - a) * (w * w * (3.0 - 2.0 * w)),
    }
}

/// Most cycle boundaries one cell may cross and draw for (a bound, not a limit in practice).
const MAX_DRAWS: i64 = 8;

pub struct Lfo {
    sr: f32,
    /// Free-running position in cycles (reset by RETRIG).
    free: f64,
    /// Beat where a synced cycle starts (0, or where RETRIG was clicked).
    anchor: f64,
    rng: u64,
    /// Index of the cycle the phase is in (a change draws a new random value).
    cycle: i64,
    draws: u32,
    /// Random values, newest first.
    hist: [f32; tel::HIST_LEN],
}

fn splitmix(x: &mut u64) -> u64 {
    *x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    let mut z = *x;
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

impl Lfo {
    pub fn new(sample_rate: f32, seed: u64) -> Self {
        let mut l = Lfo {
            sr: sample_rate,
            free: 0.0,
            anchor: 0.0,
            rng: seed,
            cycle: 0,
            draws: 0,
            hist: [0.0; tel::HIST_LEN],
        };
        for _ in 0..tel::HIST_LEN {
            l.draw();
        }
        l.draws = 0;
        l
    }

    /// A new random value in `-1..1` becomes the current one.
    fn draw(&mut self) {
        let r = (splitmix(&mut self.rng) >> 40) as f32 / (1u64 << 23) as f32 - 1.0;
        self.hist.copy_within(0..tel::HIST_LEN - 1, 1);
        self.hist[0] = r;
        self.draws = (self.draws + 1) & 0xff_ffff;
    }
}

impl Modulator for Lfo {
    fn process(
        &mut self,
        ctx: &ProcessCtx,
        params: &ParamBlock,
        _notes: &[NoteEvent],
        _sidechain: Option<&Stereo>,
        actions: &[ActionEvent],
        tel: &mut Telemetry,
    ) -> f32 {
        for a in actions {
            // a Release with no Press is ignored by construction: only Press acts
            if a.phase == ActionPhase::Press {
                self.free = 0.0;
                self.anchor = ctx.transport.beat;
                self.draw();
            }
        }
        let sync = params.index(p::SYNC).min(SYNC_BEATS.len() - 1);
        let total = if sync == 0 {
            self.free += params.get(p::RATE) as f64 * ctx.frames as f64 / self.sr as f64;
            self.free
        } else {
            // locked to the clock: a function of the beat, so it is exact however the
            // host cuts blocks and follows tempo changes
            let end =
                ctx.transport.beat + ctx.frames as f64 / ctx.transport.frames_per_beat(self.sr);
            (end - self.anchor) / SYNC_BEATS[sync]
        } + params.get(p::PHASE) as f64 / 360.0;
        let idx = total.floor() as i64;
        if idx > self.cycle {
            for _ in 0..(idx - self.cycle).min(MAX_DRAWS) {
                self.draw();
            }
        }
        self.cycle = idx;
        // (just below 1, not 1.0: an f32 that rounds up would wrap to 0 and read as the cycle's start)
        let w = ((total - idx as f64) as f32).min(1.0 - f32::EPSILON / 2.0);
        let v = shape(
            params.index(p::SHAPE),
            w,
            params.get(p::SKEW),
            self.hist[1],
            self.hist[0],
        );
        tel.words[tel::VALUE] = v;
        tel.words[tel::PHASE] = w;
        tel.words[tel::DRAWS] = self.draws as f32;
        tel.words[tel::HIST..tel::HIST + tel::HIST_LEN].copy_from_slice(&self.hist);
        v
    }

    fn reset(&mut self) {
        self.free = 0.0;
        self.anchor = 0.0;
        self.cycle = 0;
    }
}
