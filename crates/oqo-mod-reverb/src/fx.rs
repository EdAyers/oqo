//! A Dattorro plate: four input allpass diffusers into a cross-coupled two-branch tank
//! (modulated allpass, delay, damping lowpass, allpass, delay; each branch feeds the other),
//! stereo taps read from inside the tank. J. Dattorro, "Effect Design part 1", JAES 1997.
//! Delay lengths are from the paper (at 29761 Hz) scaled to the sample rate and to SIZE.

use crate::{p, tel};
use oqo_module::{
    ActionEvent, Canvas, Effect, ParamBlock, ProcessCtx, Stereo, Telemetry, View, ViewCtx,
};

/// The paper's sample rate: all lengths below are in samples at this rate.
const REF_SR: f32 = 29761.0;
/// SIZE 0..1 maps to this range of scale factors on every tank delay.
const SIZE_MIN: f32 = 0.3;
const SIZE_MAX: f32 = 1.5;
/// Longest tank delay is the paper's 4453 at the largest size, plus modulation and margin.
const MAX_DELAY_REF: f32 = 4453.0;
/// Loop gain is never allowed to reach 1 (a frozen room still fades, over minutes).
const MAX_LOOP_GAIN: f32 = 0.9995;
/// DECAY (RT60 in seconds) from which the room starts to freeze, and where it is frozen.
const FREEZE_FROM: f32 = 12.0;
const FREEZE_TO: f32 = 19.0;
/// Overall wet level: calibrated in the tests so a wet burst is about as loud as its input.
const WET_GAIN: f32 = 0.9;
/// The silence window: this many slots of `SLOT` samples each (2 s at 48 kHz) must all be
/// under `QUIET`. The longest loop (both branches at SIZE 1) is ~1.1 s, so any energy still
/// in the tank crosses the monitored nodes inside the window.
const SLOTS: usize = 32;
const SLOT: usize = 3000;
const QUIET: f32 = 2.0e-7;

/// A delay line read with a fractional delay (linear interpolation). Power-of-two buffer.
struct Line {
    buf: Vec<f32>,
    mask: usize,
    w: usize,
}

impl Line {
    fn new(max_delay: usize) -> Self {
        let n = (max_delay + 4).next_power_of_two();
        Self {
            buf: vec![0.0; n],
            mask: n - 1,
            w: 0,
        }
    }
    /// The sample written `d` samples ago (d >= 1, fractional).
    #[inline]
    fn tap(&self, d: f32) -> f32 {
        let d = d.clamp(1.0, (self.mask - 2) as f32);
        let i = d as usize;
        let f = d - i as f32;
        let a = self.buf[self.w.wrapping_sub(i) & self.mask];
        let b = self.buf[self.w.wrapping_sub(i + 1) & self.mask];
        a + (b - a) * f
    }
    #[inline]
    fn push(&mut self, x: f32) {
        self.buf[self.w & self.mask] = x;
        self.w = self.w.wrapping_add(1);
    }
    fn clear(&mut self) {
        self.buf.fill(0.0);
    }
    /// A Schroeder allpass of delay `d` and coefficient `g`: w = x + g*z; y = z - g*w.
    #[inline]
    fn allpass(&mut self, x: f32, d: f32, g: f32) -> f32 {
        let z = self.tap(d);
        let w = x + g * z;
        self.push(w);
        z - g * w
    }
}

/// Tank branch lengths (reference samples): modulated allpass, delay 1, allpass, delay 2.
const B1: [f32; 4] = [672.0, 4453.0, 1800.0, 3720.0];
const B2: [f32; 4] = [908.0, 4217.0, 2656.0, 3163.0];
const INPUT_AP: [(f32, f32); 4] = [(142.0, 0.75), (107.0, 0.75), (379.0, 0.625), (277.0, 0.625)];

struct Branch {
    map: Line,
    d1: Line,
    ap: Line,
    d2: Line,
    /// Damping lowpass state.
    lp: f32,
    /// DC blocker state (keeps a frozen room from integrating an offset).
    dc_x: f32,
    dc_y: f32,
    /// This branch's last output (the other branch's input), already multiplied by the loop gain.
    fb: f32,
    /// The same, before the loop gain (what `silent` watches: with a short DECAY the gain is
    /// tiny and the taps, which sit before it, are much louder than `fb`).
    pre: f32,
}

impl Branch {
    fn new(l: [f32; 4], k: f32) -> Self {
        let mx = |r: f32| (r * k * SIZE_MAX) as usize + 40;
        Self {
            map: Line::new(mx(l[0])),
            d1: Line::new(mx(l[1])),
            ap: Line::new(mx(l[2])),
            d2: Line::new(mx(l[3])),
            lp: 0.0,
            dc_x: 0.0,
            dc_y: 0.0,
            fb: 0.0,
            pre: 0.0,
        }
    }
    fn clear(&mut self) {
        for l in [&mut self.map, &mut self.d1, &mut self.ap, &mut self.d2] {
            l.clear();
        }
        self.lp = 0.0;
        self.dc_x = 0.0;
        self.dc_y = 0.0;
        self.fb = 0.0;
        self.pre = 0.0;
    }
}

#[inline]
fn flush(x: f32) -> f32 {
    if x.abs() < 1.0e-20 { 0.0 } else { x }
}

pub struct ReverbFx {
    sr: f32,
    /// Sample-rate factor on the reference lengths.
    k: f32,
    input: [Line; 4],
    b1: Branch,
    b2: Branch,
    /// Slewed size scale (SIZE_MIN..SIZE_MAX).
    size: f32,
    size_slew: f32,
    /// Two sine LFOs by rotation: (cos, sin) and their per-sample step.
    lfo: [(f32, f32); 2],
    lfo_step: [(f32, f32); 2],
    /// Peak of the tank nodes over the current slot, and the finished slots (a ring).
    cur: f32,
    cur_n: usize,
    slots: [f32; SLOTS],
    slot_i: usize,
    peak_tank: f32,
}

impl ReverbFx {
    pub fn new(sample_rate: f32) -> Self {
        let k = sample_rate / REF_SR;
        let step = |hz: f32| {
            let a = std::f32::consts::TAU * hz / sample_rate;
            (a.cos(), a.sin())
        };
        let mut r = Self {
            sr: sample_rate,
            k,
            input: INPUT_AP.map(|(d, _)| Line::new((d * k) as usize + 8)),
            b1: Branch::new(B1, k),
            b2: Branch::new(B2, k),
            size: 0.0,
            size_slew: 1.0 - (-1.0 / (0.1 * sample_rate)).exp(),
            lfo: [(1.0, 0.0), (0.0, 1.0)],
            lfo_step: [step(1.0), step(0.7)],
            cur: 0.0,
            cur_n: 0,
            slots: [0.0; SLOTS],
            slot_i: 0,
            peak_tank: 0.0,
        };
        // the delay tables above are sized for MAX_DELAY_REF at the largest size
        debug_assert!(MAX_DELAY_REF * SIZE_MAX * k + 40.0 < r.b1.d1.buf.len() as f32);
        r.size = size_scale(0.5);
        r
    }
}

fn size_scale(size01: f32) -> f32 {
    SIZE_MIN + (SIZE_MAX - SIZE_MIN) * size01.clamp(0.0, 1.0)
}

impl Effect for ReverbFx {
    fn process(
        &mut self,
        ctx: &ProcessCtx,
        params: &ParamBlock,
        _actions: &[ActionEvent],
        io: &mut Stereo,
        tel: &mut Telemetry,
    ) {
        let n = ctx.frames;
        let (size, decay, tone, mix) = (
            params.ramp(p::SIZE),
            params.ramp(p::DECAY),
            params.ramp(p::TONE),
            params.ramp(p::MIX),
        );
        let (k, sr) = (self.k, self.sr);
        // branch times at SIZE 1 (seconds), for the loop gain
        let t1 = B1.iter().sum::<f32>() * k / sr;
        let t2 = B2.iter().sum::<f32>() * k / sr;
        let mut wet_peak = 0.0f32;
        let mut freeze_now = 0.0f32;
        for i in 0..n {
            // --- parameters at this frame (pure functions of the host's ramps)
            let target = size_scale(size.at(i, n));
            self.size += (target - self.size) * self.size_slew;
            let s = self.size * k;
            let rt = decay.at(i, n).clamp(0.3, 20.0);
            let freeze = ((rt - FREEZE_FROM) / (FREEZE_TO - FREEZE_FROM)).clamp(0.0, 1.0);
            freeze_now = freeze;
            // gain a branch loses per pass so that the tail falls 60 dB in `rt` seconds
            let loss = -3.0 * std::f32::consts::LOG2_10 / rt;
            let g1 = (loss * t1 * self.size).exp2();
            let g2 = (loss * t2 * self.size).exp2();
            let g1 = g1 + (MAX_LOOP_GAIN - g1) * freeze;
            let g2 = g2 + (MAX_LOOP_GAIN - g2) * freeze;
            // one third of the loop's gain (in dB) at each of three points in the branch
            let (g1, g2) = (
                g1.min(MAX_LOOP_GAIN).powf(1.0 / 3.0),
                g2.min(MAX_LOOP_GAIN).powf(1.0 / 3.0),
            );
            let fc = 800.0 * 17.5f32.powf(tone.at(i, n).clamp(0.0, 1.0));
            let damp = 1.0 - (-std::f32::consts::TAU * fc / sr).exp();
            let damp = damp + (1.0 - damp) * freeze; // a frozen room does not darken
            let in_gain = 1.0 - freeze;

            // --- modulation: two sines, a few samples of excursion on the tank allpasses
            for (l, st) in self.lfo.iter_mut().zip(self.lfo_step) {
                *l = (l.0 * st.0 - l.1 * st.1, l.0 * st.1 + l.1 * st.0);
            }
            let exc = 5.0 * k;
            let (m1, m2) = (self.lfo[0].1 * exc, self.lfo[1].1 * exc);

            // --- input: mono sum through four diffusers
            let dry = [io.l[i], io.r[i]];
            let mut x = 0.5 * (dry[0] + dry[1]) * in_gain;
            for (line, (d, g)) in self.input.iter_mut().zip(INPUT_AP) {
                x = line.allpass(x, d * k, g);
            }

            // --- tank
            let (fb1, fb2) = (self.b1.fb, self.b2.fb);
            let (b1, b2) = (&mut self.b1, &mut self.b2);
            b1.fb = branch(b1, B1, s, m1, x + fb2, damp, g1);
            b2.fb = branch(b2, B2, s, m2, x + fb1, damp, g2);
            let b1 = &self.b1;
            let b2 = &self.b2;

            // --- stereo taps from inside the tank (paper's table, scaled like the lines)
            let t = |l: &Line, d: f32| l.tap(d * s);
            let wl = t(&b2.d1, 266.0) + t(&b2.d1, 2974.0) - t(&b2.ap, 1913.0) + t(&b2.d2, 1996.0)
                - t(&b1.d1, 1990.0)
                - t(&b1.ap, 187.0)
                - t(&b1.d2, 1066.0);
            let wr = t(&b1.d1, 353.0) + t(&b1.d1, 3627.0) - t(&b1.ap, 1228.0) + t(&b1.d2, 2673.0)
                - t(&b2.d1, 2111.0)
                - t(&b2.ap, 335.0)
                - t(&b2.d2, 121.0);
            let (wl, wr) = (wl * WET_GAIN, wr * WET_GAIN);

            let m = mix.at(i, n);
            io.l[i] = dry[0] + (wl - dry[0]) * m;
            io.r[i] = dry[1] + (wr - dry[1]) * m;
            wet_peak = wet_peak.max(wl.abs()).max(wr.abs());

            // --- silence bookkeeping: the loudest tank node in this slot
            self.cur = self.cur.max(b1.pre.abs()).max(b2.pre.abs()).max(x.abs());
            self.cur_n += 1;
            if self.cur_n >= SLOT {
                self.slots[self.slot_i] = self.cur;
                self.slot_i = (self.slot_i + 1) % SLOTS;
                self.cur = 0.0;
                self.cur_n = 0;
            }
        }
        self.peak_tank = self.slots.iter().fold(self.cur, |a, &b| a.max(b));
        tel.words[tel::WET] = wet_peak;
        tel.words[tel::TAIL] = self.cur.max(self.slots[(self.slot_i + SLOTS - 1) % SLOTS]);
        tel.words[tel::FREEZE] = freeze_now;
    }

    fn reset(&mut self) {
        for l in &mut self.input {
            l.clear();
        }
        self.b1.clear();
        self.b2.clear();
        self.cur = 0.0;
        self.cur_n = 0;
        self.slots = [0.0; SLOTS];
        self.peak_tank = 0.0;
    }

    /// Nothing audible left: every tank node has been under -120 dB for the whole window
    /// (longer than one trip around the tank at the largest size, so no energy hides).
    fn silent(&self) -> bool {
        self.peak_tank < QUIET
    }
}

/// One tank branch for one sample. `inp` is the diffused input plus the other branch's
/// feedback. Returns this branch's output times the loop gain.
#[inline]
fn branch(b: &mut Branch, l: [f32; 4], s: f32, m: f32, inp: f32, damp: f32, g: f32) -> f32 {
    // DC blocker (~10 Hz) keeps a frozen room from integrating an offset
    let y = inp - b.dc_x + 0.9993 * b.dc_y;
    b.dc_x = inp;
    b.dc_y = flush(y);
    // the branch's loop gain `g` is applied in three equal parts around the loop, not at one
    // point: the taps then hear a decaying signal from the first trip round, so a short
    // DECAY is short even in a big room (with one gain stage the first pass is not attenuated
    // at all and the tail cannot be shorter than one trip, ~0.5 s at SIZE 1)
    let a = b.map.allpass(y, l[0] * s + m, -0.7) * g;
    let d = b.d1.tap(l[1] * s);
    b.d1.push(a);
    b.lp += (d - b.lp) * damp;
    b.lp = flush(b.lp);
    let a2 = b.ap.allpass(b.lp * g, l[2] * s, 0.5);
    let out = b.d2.tap(l[3] * s);
    b.d2.push(a2);
    b.pre = out;
    flush(out * g)
}

/// The stage: the impulse response the settings describe. A decay envelope (log level over
/// time, so a 60 dB RT60 is a straight line down the picture), echoes under it that get
/// denser with time (size = how far apart the first ones are), darker with TONE, and a
/// glow when the room is frozen. The live tail level lights it.
pub struct ReverbView;

impl ReverbView {
    pub fn new() -> Self {
        ReverbView
    }
}

fn hash(n: u32) -> f32 {
    let mut x = n.wrapping_mul(0x9E37_79B1);
    x ^= x >> 15;
    x = x.wrapping_mul(0x85EB_CA6B);
    x ^= x >> 13;
    (x & 0xFFFF) as f32 / 65535.0
}

impl View for ReverbView {
    fn draw(&mut self, ctx: &ViewCtx, canvas: &mut dyn Canvas) {
        let (cw, ch) = canvas.size();
        if cw < 12 || ch < 4 {
            return;
        }
        let (w, h) = (cw as i32 * 2, ch as i32 * 4);
        let size = ctx.params[p::SIZE].clamp(0.0, 1.0);
        let rt = ctx.params[p::DECAY].clamp(0.3, 20.0);
        let tone = ctx.params[p::TONE].clamp(0.0, 1.0);
        let mix = ctx.params[p::MIX].clamp(0.0, 1.0);
        let freeze = ctx.telemetry.words[tel::FREEZE].clamp(0.0, 1.0);
        let live = (ctx.telemetry.words[tel::TAIL] * 3.0).clamp(0.0, 1.0);

        canvas.text(
            0,
            0,
            &format!(
                "{rt:.1}s  size {:.0}%  mix {:.0}%",
                size * 100.0,
                mix * 100.0
            ),
            0.6,
        );
        if freeze > 0.0 {
            canvas.text(cw.saturating_sub(10), 0, "FROZEN", 0.4 + 0.6 * freeze);
        }
        // time axis: 0 .. 20 s across, log-spaced is hard to read, so linear with 0.5 s of
        // history at the left edge expanded: x = sqrt(t / 20)
        let top = 6;
        let base = h - 2;
        let span = (base - top).max(4) as f32;
        let mut prev: Option<i32> = None;
        for x in 0..w {
            let u = x as f32 / (w - 1) as f32;
            let t = 20.0 * u * u;
            let env_db = -60.0 * t / rt; // straight line down to -60 dB at t = rt
            let level = (1.0 + env_db / 60.0).clamp(0.0, 1.0);
            let y = base - (level * span) as i32;
            // fill below the envelope with the echoes: density grows with t, spacing with size
            let gap = 0.01 + 0.05 * (0.3 + size);
            let echoes = (t / gap).floor() as u32;
            let on = hash(echoes.wrapping_mul(7919) ^ (x as u32 / 2)) < (t / (t + 0.4)).max(0.12);
            let bright = if on { 0.5 + 0.4 * live } else { 0.18 };
            let top_y = y.min(base);
            if let Some(py) = prev {
                for yy in py.min(top_y)..=py.max(top_y) {
                    canvas.dot(x, yy, 0.9);
                }
            }
            prev = Some(top_y);
            // darker with TONE low: the echo field loses its upper part as time goes on
            let ceiling = ((1.0 - (1.0 - tone) * (t / (t + 1.0))) * (base - top_y) as f32) as i32;
            for yy in (base - ceiling).max(top_y)..=base {
                if (yy + x) % 3 == 0 {
                    canvas.dot(x, yy, bright * (0.5 + 0.5 * freeze.max(0.4)));
                }
            }
        }
    }
}
