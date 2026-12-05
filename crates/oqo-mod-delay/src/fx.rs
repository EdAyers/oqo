use crate::desc::snap;
use crate::{p, tel};
use oqo_module::{ActionEvent, Effect, ParamBlock, ProcessCtx, Stereo, Telemetry};

/// Longest delay: one bar at this tempo (the engine never goes below 20 bpm).
const MIN_BPM: f32 = 20.0;
/// Slew of the delay time (seconds): a change of time bends the echoes like tape
/// instead of clicking.
const SLEW_S: f32 = 0.06;
/// Below this level the tail counts as gone (-110 dB).
const GONE: f32 = 3e-6;

/// Ping-pong delay: the mono sum of the input enters the left line; each echo crosses to
/// the other side on its way round. Everything per sample, so the output is the same
/// however the host cuts blocks.
pub struct Delay {
    sr: f32,
    buf: [Vec<f32>; 2],
    w: usize,
    /// Current delay in samples (slewed to the target).
    cur: f32,
    primed: bool,
    lp: [f32; 2],
    hp: [f32; 2],
    /// Estimate of the loudest thing still going round, and how long since input.
    env: f32,
    quiet: f32,
    hold: f32,
}

impl Delay {
    pub fn new(sample_rate: f32) -> Self {
        let len = (4.0 * 60.0 / MIN_BPM * sample_rate) as usize + 8;
        Self {
            sr: sample_rate,
            buf: [vec![0.0; len], vec![0.0; len]],
            w: 0,
            cur: 1.0,
            primed: false,
            lp: [0.0; 2],
            hp: [0.0; 2],
            env: 0.0,
            quiet: 1e9,
            hold: 0.0,
        }
    }

    fn read(&self, c: usize, delay: f32) -> f32 {
        let len = self.buf[c].len();
        let d = delay.clamp(1.0, (len - 4) as f32);
        let whole = d as usize;
        let frac = d - whole as f32;
        let a = self.buf[c][(self.w + len - whole) % len];
        let b = self.buf[c][(self.w + len - whole - 1) % len];
        a + (b - a) * frac
    }
}

impl Effect for Delay {
    fn process(
        &mut self,
        ctx: &ProcessCtx,
        params: &ParamBlock,
        _actions: &[ActionEvent],
        io: &mut Stereo,
        tel: &mut Telemetry,
    ) {
        let n = ctx.frames;
        let (time, fb, tone, mix) = (
            params.ramp(p::TIME),
            params.ramp(p::FEEDBK),
            params.ramp(p::TONE),
            params.ramp(p::MIX),
        );
        let bpm = ctx.transport.tempo_bpm.clamp(MIN_BPM, 400.0);
        let samples_per_beat = 60.0 / bpm * self.sr;
        let slew = 1.0 - (-1.0 / (SLEW_S * self.sr)).exp();
        let max = (self.buf[0].len() - 4) as f32;
        let (mut pin, mut pwet) = (0.0f32, 0.0f32);
        let mut fb_last = 0.0;
        for i in 0..n {
            let target = (snap(time.at(i, n)).0 * samples_per_beat).clamp(1.0, max);
            if !self.primed {
                self.cur = target;
                self.primed = true;
            }
            self.cur += (target - self.cur) * slew;
            let (f, t, m) = (fb.at(i, n), tone.at(i, n), mix.at(i, n));
            fb_last = f;
            // the loop filter: tone < 0 closes a lowpass (18 kHz down to 600 Hz), > 0 opens
            // a highpass (20 Hz up to 1.2 kHz)
            let fc_lp = 18_000.0 * (600.0f32 / 18_000.0).powf((-t).max(0.0));
            let fc_hp = 20.0 * (1_200.0f32 / 20.0).powf(t.max(0.0));
            let a_lp = 1.0 - (-std::f32::consts::TAU * fc_lp / self.sr).exp();
            let a_hp = 1.0 - (-std::f32::consts::TAU * fc_hp / self.sr).exp();

            let echo = [self.read(0, self.cur), self.read(1, self.cur)];
            let mut fed = [0.0f32; 2];
            for c in 0..2 {
                // the echo that goes round passes the tone filter once per trip
                self.lp[c] += (echo[c] - self.lp[c]) * a_lp;
                self.hp[c] += (self.lp[c] - self.hp[c]) * a_hp;
                fed[c] = (self.lp[c] - self.hp[c]) * f;
            }
            let (l, r) = (io.l[i], io.r[i]);
            let mono = 0.5 * (l + r);
            pin = pin.max(mono.abs());
            let (wl, wr) = (mono + fed[1], fed[0]);
            let len = self.buf[0].len();
            self.buf[0][self.w] = wl;
            self.buf[1][self.w] = wr;
            self.w = (self.w + 1) % len;
            io.l[i] = l + echo[0] * m;
            io.r[i] = r + echo[1] * m;
            pwet = pwet.max(echo[0].abs().max(echo[1].abs()) * m);
            self.env = self.env.max(wl.abs().max(wr.abs()));
        }
        // flush tiny filter state: a decaying tail must not end in denormals
        for v in self.lp.iter_mut().chain(self.hp.iter_mut()) {
            if v.abs() < 1e-20 {
                *v = 0.0;
            }
        }
        // tail bookkeeping (for `silent`): while input arrives the loop is full; after it
        // stops the loudest echo decays by the feedback once per trip of the longest delay
        // used since, and nothing is gone before one trip has played out
        self.hold = self.hold.max(self.cur);
        if pin > 1e-6 {
            self.quiet = 0.0;
            self.hold = self.cur;
        } else {
            self.quiet += n as f32;
            self.env *= fb_last.max(0.0).powf(n as f32 / self.hold.max(1.0));
        }
        tel.words[tel::IN] = pin;
        tel.words[tel::WET] = pwet;
        tel.words[tel::SECONDS] = self.cur / self.sr;
        tel.words[tel::RINGING] = (!self.silent()) as u8 as f32;
    }

    fn reset(&mut self) {
        for b in &mut self.buf {
            b.iter_mut().for_each(|x| *x = 0.0);
        }
        self.lp = [0.0; 2];
        self.hp = [0.0; 2];
        self.env = 0.0;
        self.quiet = 1e9;
    }

    fn silent(&self) -> bool {
        self.quiet > self.hold + 64.0 && self.env < GONE
    }
}
