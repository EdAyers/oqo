use crate::desc::{DIV_BEATS, HOLD, snap};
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

/// Smooth snap: when the lock changes (free -> division, division -> division) the phase
/// would jump to the beat-locked one. Instead it keeps going from where it was and the gap
/// closes exponentially with this time constant (in seconds; 5 tau = 99%): a quick glide
/// that still lands exactly on the beat. `0.0` is the old hard jump (to compare).
pub const SNAP_TAU: f32 = 0.06;
/// Below this gap (in cycles) the glide is over and the phase is exactly the beat's.
const SNAP_DONE: f64 = 1e-4;

pub struct Lfo {
    sr: f32,
    /// Free-running position in cycles (reset by RETRIG).
    free: f64,
    /// Beat where a synced cycle starts (0, or where RETRIG was clicked).
    anchor: f64,
    /// The tempo division RATE is locked to, with the RATE it was locked at: the lock holds
    /// while RATE stays put (so it follows tempo changes) and is re-decided when it moves.
    lock: Option<(usize, f32)>,
    /// Phase (cycles, PHASE param excluded) left over from a snap, decaying to 0; added to
    /// a locked phase so a lock change glides instead of jumping.
    offset: f64,
    /// Time constant of that glide (`SNAP_TAU`; 0 = hard jump, kept settable to compare).
    snap_tau: f32,
    /// Phase (cycles, PHASE excluded) and Hz at the end of the last call, to continue from.
    last_base: f64,
    last_hz: f64,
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
            lock: None,
            offset: 0.0,
            snap_tau: SNAP_TAU,
            last_base: 0.0,
            last_hz: 0.0,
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

    /// Same, with another snap glide time constant in seconds (0 = the old hard jump).
    pub fn with_snap_tau(mut self, tau: f32) -> Self {
        self.snap_tau = tau;
        self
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
                self.offset = 0.0;
                self.anchor = ctx.transport.beat;
                self.draw();
            }
        }
        let rate = params.get(p::RATE);
        let bpm = ctx.transport.tempo_bpm;
        let old = self.lock;
        self.lock = match self.lock {
            Some((d, at)) if rate < at * HOLD && rate > at / HOLD => Some((d, at)),
            _ => snap(rate, bpm).map(|d| (d, rate)),
        };
        let frames = ctx.frames as f64;
        // (the very first call has no phase to continue from)
        let started = self.last_hz > 0.0;
        let moved = started && old.map(|l| l.0) != self.lock.map(|l| l.0);
        // where the phase would be now had nothing changed (its last Hz carried on)
        let expect = self.last_base + self.last_hz * frames / self.sr as f64;
        let (base, hz) = if let Some((d, _)) = self.lock {
            // locked to the clock: a function of the beat, so it is exact however the
            // host cuts blocks and follows tempo changes
            let end = ctx.transport.beat + frames / ctx.transport.frames_per_beat(self.sr);
            let target = (end - self.anchor) / DIV_BEATS[d];
            if moved && self.snap_tau > 0.0 {
                // continue from `expect`; the gap to the beat (shortest way round) closes below
                let gap = expect - target;
                self.offset = gap - gap.round();
            } else if moved {
                self.offset = 0.0;
            }
            if self.offset != 0.0 {
                self.offset *= (-frames / (self.snap_tau as f64 * self.sr as f64)).exp();
                if self.offset.abs() < SNAP_DONE {
                    self.offset = 0.0;
                }
            }
            (target + self.offset, crate::desc::div_hz(d, bpm))
        } else {
            if moved && old.is_some() && self.snap_tau > 0.0 {
                // left a division: the free phase carries on from the one we were at
                self.free = self.last_base;
            }
            self.offset = 0.0;
            self.free += rate as f64 * frames / self.sr as f64;
            (self.free, rate)
        };
        self.last_base = base;
        self.last_hz = hz as f64;
        let total = base + params.get(p::PHASE) as f64 / 360.0;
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
        tel.words[tel::DIV] = self.lock.map_or(0.0, |(d, _)| d as f32 + 1.0);
        tel.words[tel::HZ] = hz;
        tel.words[tel::HIST..tel::HIST + tel::HIST_LEN].copy_from_slice(&self.hist);
        v
    }

    fn reset(&mut self) {
        self.free = 0.0;
        self.anchor = 0.0;
        self.lock = None;
        self.offset = 0.0;
        self.last_base = 0.0;
        self.last_hz = 0.0;
        self.cycle = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::desc::{DIVS, div_hz};
    use oqo_module::{Ramp, Scale, Transport};

    /// One 64-frame cell at `bpm`, beat `beat`; returns (locked division or none, Hz in effect).
    fn cell(l: &mut Lfo, rate: f32, bpm: f32, beat: f64) -> (Option<usize>, f32) {
        let t = Transport {
            sample_pos: 0,
            beat,
            tempo_bpm: bpm,
            playing: true,
            beats_per_bar: 4,
        };
        let ctx = ProcessCtx {
            frames: 64,
            sample_rate: 48_000.0,
            transport: &t,
            scale: &Scale::MAJOR,
        };
        let ramps = [rate, 0.0, 0.0, 0.0].map(Ramp::flat);
        let mut tel = Telemetry::default();
        let v = l.process(
            &ctx,
            &ParamBlock { values: &ramps },
            &[],
            None,
            &[],
            &mut tel,
        );
        assert!((-1.0..=1.0).contains(&v));
        let d = tel.words[tel::DIV] as usize;
        (d.checked_sub(1), tel.words[tel::HZ])
    }

    /// One 64-frame cell at 120 BPM (beat from `n`), returns (phase telemetry, value, Hz).
    fn step(l: &mut Lfo, n: u64, rate: f32) -> (f32, f32, f32) {
        let t = Transport {
            sample_pos: 0,
            beat: n as f64 * 64.0 / 24_000.0,
            tempo_bpm: 120.0,
            playing: true,
            beats_per_bar: 4,
        };
        let ctx = ProcessCtx {
            frames: 64,
            sample_rate: 48_000.0,
            transport: &t,
            scale: &Scale::MAJOR,
        };
        let ramps = [rate, 0.0, 0.0, 0.0].map(Ramp::flat);
        let mut tel = Telemetry::default();
        let v = l.process(
            &ctx,
            &ParamBlock { values: &ramps },
            &[],
            None,
            &[],
            &mut tel,
        );
        (tel.words[tel::PHASE], v, tel.words[tel::HZ])
    }

    /// Largest phase step per cell beyond what the Hz in effect explains, sweeping RATE
    /// 0.5 -> 12 Hz and back at 120 BPM (through every detent, twice), in cycles.
    fn max_phase_excess(tau: f32) -> f32 {
        let mut l = Lfo::new(48_000.0, 1).with_snap_tau(tau);
        let (cells, mut prev, mut worst) = (30_000u64, None, 0.0f32);
        for n in 0..cells {
            let x = if n < cells / 2 { n } else { cells - n } as f32 / (cells / 2) as f32;
            let rate = 0.5 * 24.0f32.powf(x);
            let (w, _, hz) = step(&mut l, n, rate);
            if let Some(pw) = prev {
                let d: f32 = w - pw - hz * 64.0 / 48_000.0;
                worst = worst.max((d - d.round()).abs());
            }
            prev = Some(w);
        }
        worst
    }

    #[test]
    fn snapping_does_not_jump_the_phase() {
        let (hard, smooth) = (max_phase_excess(0.0), max_phase_excess(SNAP_TAU));
        eprintln!("max phase step beyond the Hz: hard {hard:.4} cycles, smooth {smooth:.4}");
        assert!(hard > 0.1, "the old jump should be big: {hard}");
        assert!(smooth < 0.02, "{smooth}");
    }

    #[test]
    fn a_snap_lands_exactly_on_the_beat() {
        let mut a = Lfo::new(48_000.0, 1);
        let mut b = Lfo::new(48_000.0, 1);
        // a runs free at 3 Hz, then RATE goes to the 1/8 (4 Hz at 120); b was there all along
        for n in 0..300 {
            step(&mut a, n, 3.0);
        }
        for n in 0..8_000 {
            step(&mut b, n, 4.0);
            if n >= 300 {
                step(&mut a, n, 4.0);
            }
        }
        let want = step(&mut b, 8_000, 4.0).0;
        let got = step(&mut a, 8_000, 4.0).0;
        assert!(
            (got - want).abs() < 1e-3 || (got - want).abs() > 0.999,
            "{got} {want}"
        );
    }

    #[test]
    fn rate_snaps_to_a_division_near_it_and_is_free_between() {
        let mut l = Lfo::new(48_000.0, 1);
        // 120 BPM: 1/8 = 4 Hz. Inside the window (+-8%) it is the 1/8, at the exact Hz of it
        for hz in [4.0, 3.8, 4.2] {
            let (d, eff) = cell(&mut l, hz, 120.0, 0.0);
            assert_eq!(d.map(|d| DIVS[d]), Some("1/8"), "{hz}");
            assert_eq!(eff, 4.0);
        }
        // between detents: free Hz, and the Hz is what the strip says
        for hz in [0.1, 0.3, 3.0, 5.0, 10.0, 18.0] {
            let (d, eff) = cell(&mut l, hz, 120.0, 0.0);
            assert_eq!((d, eff), (None, hz), "{hz}");
        }
        // every division is reachable at 120 BPM and lands on its own Hz
        for (d, name) in DIVS.iter().enumerate() {
            let hz = div_hz(d, 120.0);
            if hz <= 20.0 {
                assert_eq!(cell(&mut l, hz, 120.0, 0.0), (Some(d), hz), "{name}");
            }
        }
    }

    #[test]
    fn a_snapped_rate_follows_tempo_and_a_free_one_does_not() {
        let mut l = Lfo::new(48_000.0, 1);
        // set at 120 BPM on the 1/8, then the tempo moves with RATE untouched
        assert_eq!(cell(&mut l, 4.0, 120.0, 0.0), (Some(5), 4.0));
        for (bpm, hz) in [(150.0, 5.0), (90.0, 3.0), (60.0, 2.0), (120.0, 4.0)] {
            assert_eq!(cell(&mut l, 4.0, bpm, 0.0), (Some(5), hz), "{bpm} bpm");
        }
        // touching RATE re-decides against the current tempo: 4.1 Hz is not near the
        // 1/8 at 150 BPM (5 Hz), so it is free now
        assert_eq!(cell(&mut l, 4.1, 150.0, 0.0), (None, 4.1));
        // a free rate stays free through tempo changes that do not bring a division to it
        let mut l = Lfo::new(48_000.0, 1);
        for bpm in [120.0, 150.0, 70.0] {
            assert_eq!(cell(&mut l, 3.0, bpm, 0.0), (None, 3.0), "{bpm} bpm");
        }
    }

    #[test]
    fn a_locked_lfo_is_a_function_of_the_beat() {
        // same beat -> same phase however long it has been running; free one is not
        let (mut a, mut b) = (Lfo::new(48_000.0, 1), Lfo::new(48_000.0, 1));
        for i in 0..50 {
            cell(&mut a, 4.0, 120.0, i as f64 * 0.01);
        }
        let t = |l: &mut Lfo| {
            let tr = Transport {
                sample_pos: 0,
                beat: 3.0,
                tempo_bpm: 120.0,
                playing: true,
                beats_per_bar: 4,
            };
            let ctx = ProcessCtx {
                frames: 64,
                sample_rate: 48_000.0,
                transport: &tr,
                scale: &Scale::MAJOR,
            };
            let ramps = [4.0, 0.0, 0.0, 0.0].map(Ramp::flat);
            let mut tel = Telemetry::default();
            l.process(
                &ctx,
                &ParamBlock { values: &ramps },
                &[],
                None,
                &[],
                &mut tel,
            );
            tel.words[tel::PHASE]
        };
        assert_eq!(t(&mut a), t(&mut b));
    }
}
