//! Each effect check must bite: a deliberately broken effect per check, and the message
//! must name the problem. `GOOD` (a short feedback comb with a drive and a dry/wet mix) is
//! the control: it passes everything.

use oqo_harness::{Check, Options, Status, effect, run};
use oqo_module::*;
use std::sync::atomic::{AtomicU64, Ordering};

#[global_allocator]
static A: oqo_harness::alloc::CountingAlloc = oqo_harness::alloc::CountingAlloc;

const GOOD: u8 = 0;
const OUT_OF_RANGE: u8 = 1; // the wet path is 40x
const NAN: u8 = 2;
const DENORMAL: u8 = 3; // a decaying state never flushed
const BYPASS_BROKEN: u8 = 4; // the dry path is changed at mix 0
const LATENCY: u8 = 5; // the dry path is delayed 64 frames
const DEAD_PARAM: u8 = 6; // DRIVE is read and ignored
const TAIL_FOREVER: u8 = 7; // loop gain 1
const SILENT_LIES: u8 = 8; // silent() always true
const CHUNK_DEPENDENT: u8 = 9; // reads params once per call
const NONDET: u8 = 10; // a global counter
const ALLOC: u8 = 11;
const SLOW: u8 = 12;
const VIEW_PANIC: u8 = 13;
const VIEW_BLANK: u8 = 14;
const SELF_NOISE: u8 = 15; // adds DC when there is no input

static PARAMS: [ParamDesc; 3] = [
    ParamDesc::continuous(
        "feedbk",
        "FEEDBK",
        0.0,
        0.9,
        Curve::Linear,
        Unit::Percent,
        0.5,
    ),
    ParamDesc::continuous("drive", "DRIVE", 0.5, 4.0, Curve::Exp, Unit::Ratio, 1.5),
    ParamDesc::continuous("mix", "MIX", 0.0, 1.0, Curve::Linear, Unit::Percent, 0.5),
];
static PAGES: [PageDesc; 1] = [PageDesc {
    title: "COMB",
    params: &[0, 1, 2],
}];
static DESC: ModuleDesc = ModuleDesc {
    about: "",
    id: "broken-fx",
    name: "TEST",
    kind: Kind::Effect {
        slot: EffectSlot::Space,
    },
    params: &PARAMS,
    pages: &PAGES,
    action: None,
    presets: &[],
    telemetry: &["level"],
};

static INSTANCES: AtomicU64 = AtomicU64::new(0);
const LEN: usize = 2400;

struct Fx<const F: u8> {
    buf: Vec<[f32; 2]>,
    w: usize,
    calls: u64,
    quiet: usize,
    env: f32,
    decay: f32,
    late: Vec<[f32; 2]>,
}

impl<const F: u8> Fx<F> {
    fn new() -> Self {
        Fx {
            buf: vec![[0.0; 2]; LEN],
            w: 0,
            calls: 0,
            quiet: 1 << 30,
            env: 0.0,
            decay: 1.0,
            late: vec![[0.0; 2]; 64],
        }
    }
}

impl<const F: u8> Effect for Fx<F> {
    fn process(
        &mut self,
        ctx: &ProcessCtx,
        p: &ParamBlock,
        _: &[ActionEvent],
        io: &mut Stereo,
        tel: &mut Telemetry,
    ) {
        self.calls += 1;
        let n = ctx.frames;
        let fb_end = p.get(0);
        let mut peak = 0.0f32;
        let mut heard = false;
        for i in 0..n {
            let (fb, drive, mix) = if F == CHUNK_DEPENDENT {
                (fb_end, p.get(1), p.get(2))
            } else {
                (p.ramp(0).at(i, n), p.ramp(1).at(i, n), p.ramp(2).at(i, n))
            };
            let fb = if F == TAIL_FOREVER { 1.0 } else { fb };
            let drive = if F == DEAD_PARAM { 1.5 } else { drive };
            for c in 0..2 {
                let mut x = if c == 0 { io.l[i] } else { io.r[i] };
                if F == LATENCY {
                    // a lookahead-style block delay of 64 frames on everything
                    std::mem::swap(&mut x, &mut self.late[self.w % 64][c]);
                }
                heard |= x.abs() > 1e-6;
                let echo = self.buf[self.w][c];
                let y = (x * drive).tanh();
                self.buf[self.w][c] = y + echo * fb;
                let mut wet = echo + y;
                if F == OUT_OF_RANGE {
                    wet *= 40.0;
                }
                let dry = if F == BYPASS_BROKEN { x * 0.9 } else { x };
                let mut out = dry + (wet - dry) * mix;
                if F == DENORMAL {
                    // a gain that decays into the subnormal range and stays there
                    self.decay = (self.decay * 0.99).max(1e-44);
                    out *= self.decay;
                }
                if F == SELF_NOISE {
                    out += 2e-3;
                }
                if F == NAN && self.calls.is_multiple_of(3000) {
                    out = f32::NAN;
                }
                if c == 0 {
                    io.l[i] = out;
                } else {
                    io.r[i] = out;
                }
                peak = peak.max(out.abs());
            }
            self.w = (self.w + 1) % LEN;
        }
        if F == NONDET {
            io.l[0] += INSTANCES.fetch_add(1, Ordering::Relaxed) as f32 * 1e-4;
        }
        if F == ALLOC && self.calls.is_multiple_of(10) {
            let mut v: Vec<u8> = Vec::with_capacity(8);
            v.push(1);
            std::hint::black_box(&v);
        }
        if F == SLOW {
            let mut x = 0.0f32;
            for k in 0..60_000 {
                x += (k as f32 * 0.001).sin();
            }
            std::hint::black_box(x);
        }
        if heard {
            self.quiet = 0;
            self.env = peak;
        } else {
            self.quiet += n;
            self.env *= p.get(0).powf(n as f32 / LEN as f32);
        }
        tel.words[0] = peak;
    }
    fn reset(&mut self) {
        self.buf.iter_mut().for_each(|b| *b = [0.0; 2]);
        self.quiet = 1 << 30;
        self.env = 0.0;
    }
    fn silent(&self) -> bool {
        if F == SILENT_LIES {
            return true;
        }
        self.quiet > LEN + 64 && self.env < 1e-6
    }
}

struct V<const F: u8>;
impl<const F: u8> View for V<F> {
    fn draw(&mut self, ctx: &ViewCtx, c: &mut dyn Canvas) {
        let (w, h) = c.size();
        if F == VIEW_BLANK {
            return;
        }
        if F == VIEW_PANIC && w < 8 {
            let v: Vec<u8> = Vec::new();
            let _ = std::hint::black_box(v[w]);
        }
        if w < 8 || h < 2 {
            return;
        }
        c.text(0, 0, &format!("fb {:.2}", ctx.params[0]), 0.7);
        let x = (ctx.params[2].clamp(0.0, 1.0) * (w * 2 - 1) as f32) as i32;
        c.dot(x, (h * 2) as i32, 1.0);
        c.dot((ctx.params[0] * (w * 2 - 1) as f32) as i32, 2, 1.0);
    }
}

const fn entry<const F: u8>() -> ModuleEntry {
    ModuleEntry {
        desc: &DESC,
        create: |_| ModuleInstance::Effect(Box::new(Fx::<F>::new())),
        view: || Box::new(V::<F>),
    }
}

static E_GOOD: ModuleEntry = entry::<GOOD>();
static E_RANGE: ModuleEntry = entry::<OUT_OF_RANGE>();
static E_NAN: ModuleEntry = entry::<NAN>();
static E_DENORMAL: ModuleEntry = entry::<DENORMAL>();
static E_BYPASS: ModuleEntry = entry::<BYPASS_BROKEN>();
static E_LATENCY: ModuleEntry = entry::<LATENCY>();
static E_DEAD: ModuleEntry = entry::<DEAD_PARAM>();
static E_TAIL: ModuleEntry = entry::<TAIL_FOREVER>();
static E_LIES: ModuleEntry = entry::<SILENT_LIES>();
static E_CHUNK: ModuleEntry = entry::<CHUNK_DEPENDENT>();
static E_NONDET: ModuleEntry = entry::<NONDET>();
static E_ALLOC: ModuleEntry = entry::<ALLOC>();
static E_SLOW: ModuleEntry = entry::<SLOW>();
static E_VPANIC: ModuleEntry = entry::<VIEW_PANIC>();
static E_VBLANK: ModuleEntry = entry::<VIEW_BLANK>();
static E_NOISE: ModuleEntry = entry::<SELF_NOISE>();

fn fails(c: Check, words: &[&str]) {
    assert_eq!(c.status, Status::Fail, "expected a failure: {c:?}");
    let text = format!("{} {}", c.summary, c.fix).to_lowercase();
    for w in words {
        assert!(text.contains(w), "message lacks {w:?}: {c:?}");
    }
}

#[test]
fn the_good_effect_passes_every_check() {
    let rep = run(&E_GOOD, &Options { out_dir: None });
    println!("{}", rep.render());
    assert!(rep.failures().is_empty(), "{}", rep.render());
    assert!(
        rep.checks.iter().all(|c| c.status == Status::Pass),
        "{}",
        rep.render()
    );
    for name in [
        "output",
        "bypass",
        "latency",
        "params",
        "tail",
        "chunks",
        "determinism",
        "realtime",
        "cpu",
        "view",
    ] {
        assert!(rep.check(name).is_some(), "no {name} check");
    }
}

#[test]
fn output_bites_on_out_of_range_nan_denormals_and_self_noise() {
    fails(effect::output(&E_RANGE), &["peak", "±8"]);
    fails(effect::output(&E_NAN), &["nan"]);
    fails(effect::output(&E_DENORMAL), &["denormal", "flush"]);
    fails(effect::output(&E_NOISE), &["silent input", "dc"]);
}

#[test]
fn bypass_bites_when_mix_zero_is_not_the_dry_signal() {
    fails(effect::bypass(&E_BYPASS), &["mix at 0", "dry"]);
}

#[test]
fn latency_bites_on_a_delayed_dry_path() {
    fails(effect::latency(&E_LATENCY), &["latency", "samples"]);
}

#[test]
fn params_bites_on_a_dead_param() {
    fails(effect::params(&E_DEAD), &["drive", "change nothing"]);
}

#[test]
fn tail_bites_on_an_endless_loop_and_on_a_silent_that_lies() {
    fails(effect::tail(&E_TAIL), &["tail", "10 s"]);
    fails(effect::tail(&E_LIES), &["silent()", "audible"]);
}

#[test]
fn chunks_bites_when_params_are_read_once_per_call() {
    fails(effect::chunks(&E_CHUNK), &["pieces", "ramp"]);
}

#[test]
fn determinism_bites_on_global_state() {
    fails(effect::determinism(&E_NONDET), &["same seed", "static"]);
}

#[test]
fn realtime_bites_on_allocation() {
    fails(effect::realtime(&E_ALLOC), &["allocation", "audio thread"]);
}

#[test]
fn cpu_bites_on_a_slow_effect() {
    fails(effect::cpu(&E_SLOW), &["% of a core", "too slow"]);
}

#[test]
fn view_bites_on_a_panic_and_a_blank_stage() {
    fails(effect::view(&E_VPANIC, None).0, &["panicked", "3x1"]);
    fails(effect::view(&E_VBLANK, None).0, &["empty"]);
}

#[test]
fn the_registered_effects_pass() {
    for e in [
        &oqo_mod_drive::ENTRY,
        &oqo_mod_delay::ENTRY,
        &oqo_mod_glue::ENTRY,
    ] {
        let rep = run(e, &Options { out_dir: None });
        assert!(rep.failures().is_empty(), "{}", rep.render());
    }
}
