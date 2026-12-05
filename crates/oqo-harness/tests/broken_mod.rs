//! Each modulator check must bite: a deliberately broken modulator per check, and the
//! message must name the problem. `GOOD` (a sine/square oscillator) is the control: it
//! passes everything.

use oqo_harness::{Check, Options, Status, modulator, run};
use oqo_module::*;
use std::sync::atomic::{AtomicU64, Ordering};

#[global_allocator]
static A: oqo_harness::alloc::CountingAlloc = oqo_harness::alloc::CountingAlloc;

const GOOD: u8 = 0;
const OUT_OF_RANGE: u8 = 1;
const NAN: u8 = 2;
const STUCK: u8 = 3;
const DEAD_PARAM: u8 = 4;
const SPLIT_DEPENDENT: u8 = 5; // advances once per call, not per frame
const NONDET: u8 = 6; // a global counter
const ALLOC: u8 = 7;
const SLOW: u8 = 8;
const VIEW_PANIC: u8 = 9;
const VIEW_BLANK: u8 = 10;

static PARAMS: [ParamDesc; 2] = [
    ParamDesc::continuous("rate", "RATE", 0.1, 20.0, Curve::Exp, Unit::Hz, 2.0),
    ParamDesc::stepped("shape", "SHAPE", &["SIN", "SQR"], 0),
];
static PAGES: [PageDesc; 1] = [PageDesc {
    title: "WAVE",
    params: &[0, 1],
}];
static DESC: ModuleDesc = ModuleDesc {
    about: "",
    id: "broken-mod",
    name: "TEST",
    kind: Kind::Modulator {
        polarity: Polarity::Bipolar,
        sidechain: false,
    },
    params: &PARAMS,
    pages: &PAGES,
    action: None,
    presets: &[],
    telemetry: &["value", "phase"],
};

static INSTANCES: AtomicU64 = AtomicU64::new(0);

struct M<const F: u8> {
    phase: f64,
    calls: u64,
}

impl<const F: u8> Modulator for M<F> {
    fn process(
        &mut self,
        ctx: &ProcessCtx,
        p: &ParamBlock,
        _: &[NoteEvent],
        _: Option<&Stereo>,
        _: &[ActionEvent],
        tel: &mut Telemetry,
    ) -> f32 {
        self.calls += 1;
        let step = p.get(0) as f64 / ctx.sample_rate as f64;
        self.phase += if F == SPLIT_DEPENDENT {
            step * 64.0
        } else {
            step * ctx.frames as f64
        };
        let ph = self.phase
            + if F == NONDET {
                INSTANCES.fetch_add(1, Ordering::Relaxed) as f64 * 0.37
            } else {
                0.0
            };
        let w = (ph - ph.floor()) as f32;
        let square = F != DEAD_PARAM && p.index(1) == 1;
        let mut v = if square {
            if w < 0.5 { 1.0 } else { -1.0 }
        } else {
            (w * std::f32::consts::TAU).sin()
        };
        match F {
            OUT_OF_RANGE => v *= 2.5,
            STUCK => v = 0.4,
            ALLOC if self.calls.is_multiple_of(10) => {
                let mut b: Vec<u8> = Vec::with_capacity(8);
                b.push(1);
                std::hint::black_box(&b);
            }
            SLOW => {
                let mut x = 0.0f32;
                for i in 0..20_000 {
                    x += (i as f32 * 0.001).sin();
                }
                std::hint::black_box(x);
            }
            _ => {}
        }
        tel.words[0] = v;
        tel.words[1] = w;
        if F == NAN && self.calls.is_multiple_of(500) {
            return f32::NAN;
        }
        v
    }
    fn reset(&mut self) {
        self.phase = 0.0;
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
        c.text(0, 0, &format!("value {:+.2}", ctx.telemetry.words[0]), 0.7);
        let x = (ctx.telemetry.words[1].clamp(0.0, 1.0) * (w * 2 - 1) as f32) as i32;
        c.dot(x, (h * 2) as i32, 1.0);
    }
}

const fn entry<const F: u8>() -> ModuleEntry {
    ModuleEntry {
        desc: &DESC,
        create: |_| {
            ModuleInstance::Modulator(Box::new(M::<F> {
                phase: 0.0,
                calls: 0,
            }))
        },
        view: || Box::new(V::<F>),
    }
}

static E_GOOD: ModuleEntry = entry::<GOOD>();
static E_RANGE: ModuleEntry = entry::<OUT_OF_RANGE>();
static E_NAN: ModuleEntry = entry::<NAN>();
static E_STUCK: ModuleEntry = entry::<STUCK>();
static E_DEAD: ModuleEntry = entry::<DEAD_PARAM>();
static E_SPLIT: ModuleEntry = entry::<SPLIT_DEPENDENT>();
static E_NONDET: ModuleEntry = entry::<NONDET>();
static E_ALLOC: ModuleEntry = entry::<ALLOC>();
static E_SLOW: ModuleEntry = entry::<SLOW>();
static E_VPANIC: ModuleEntry = entry::<VIEW_PANIC>();
static E_VBLANK: ModuleEntry = entry::<VIEW_BLANK>();

fn fails(c: Check, words: &[&str]) {
    assert_eq!(c.status, Status::Fail, "expected a failure: {c:?}");
    let text = format!("{} {}", c.summary, c.fix).to_lowercase();
    for w in words {
        assert!(text.contains(w), "message lacks {w:?}: {c:?}");
    }
}

#[test]
fn the_good_modulator_passes_every_check() {
    let rep = run(&E_GOOD, &Options { out_dir: None });
    println!("{}", rep.render());
    assert!(rep.failures().is_empty(), "{}", rep.render());
    assert!(
        rep.checks.iter().all(|c| c.status == Status::Pass),
        "{}",
        rep.render()
    );
    for name in [
        "range",
        "moves",
        "params",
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
fn range_bites_on_out_of_range_and_nan_values() {
    fails(modulator::range(&E_RANGE), &["outside", "-1..1"]);
    fails(modulator::range(&E_NAN), &["not finite", "nan"]);
}

#[test]
fn moves_bites_on_a_constant() {
    fails(modulator::moves(&E_STUCK), &["constant"]);
}

#[test]
fn params_bites_on_a_dead_param() {
    fails(modulator::params(&E_DEAD), &["shape", "change nothing"]);
}

#[test]
fn chunks_bites_when_state_advances_per_call() {
    fails(modulator::chunks(&E_SPLIT), &["ctx.frames", "pieces"]);
}

#[test]
fn determinism_bites_on_global_state() {
    fails(modulator::determinism(&E_NONDET), &["same seed", "static"]);
}

#[test]
fn realtime_bites_on_allocation() {
    fails(
        modulator::realtime(&E_ALLOC),
        &["allocation", "audio thread"],
    );
}

#[test]
fn cpu_bites_on_a_slow_modulator() {
    fails(
        modulator::cpu(&E_SLOW),
        &["% of a core", "once per 64 frames"],
    );
}

#[test]
fn view_bites_on_a_panic_and_a_blank_stage() {
    fails(modulator::view(&E_VPANIC, None).0, &["panicked", "3x1"]);
    fails(modulator::view(&E_VBLANK, None).0, &["empty"]);
}

#[test]
fn the_registered_modulators_pass() {
    let rep = run(&oqo_mod_lfo::ENTRY, &Options { out_dir: None });
    assert!(rep.failures().is_empty(), "{}", rep.render());
}
