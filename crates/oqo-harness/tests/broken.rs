//! Each harness check must bite: a deliberately broken module per check, and the
//! message must name the problem. `Fault::Good` is the control: it passes everything.

use oqo_harness::{Check, Options, Status, checks, run, view};
use oqo_module::*;

#[global_allocator]
static A: oqo_harness::alloc::CountingAlloc = oqo_harness::alloc::CountingAlloc;

// fault ids (const generics keep `create`/`view` plain fn pointers)
const GOOD: u8 = 0;
const NAN: u8 = 1;
const ALLOC: u8 = 2;
const DEAD_PARAM: u8 = 3;
const HANG: u8 = 4;
const SPLIT_DEPENDENT: u8 = 5;
const LOUD: u8 = 6;
const SILENT: u8 = 7;
const HOG: u8 = 8;
const PANIC: u8 = 9;
const OWN_GOOD: u8 = 10;
const VIEW_PANIC: u8 = 11;
const VIEW_BLANK: u8 = 12;
const VIEW_STATIC: u8 = 13;
const DENORMAL: u8 = 14;
const CHOICE_NAN: u8 = 15;
const CHOICE_ALLOC: u8 = 16;
const CHOICE_LOUD: u8 = 17;

static PARAMS: [ParamDesc; 2] = [
    ParamDesc::continuous("tone", "TONE", 200.0, 8000.0, Curve::Exp, Unit::Hz, 2000.0),
    ParamDesc::continuous("fine", "FINE", 0.0, 50.0, Curve::Linear, Unit::Cents, 0.0),
];
static STEP_PARAMS: [ParamDesc; 3] = [
    ParamDesc::continuous("tone", "TONE", 200.0, 8000.0, Curve::Exp, Unit::Hz, 2000.0),
    ParamDesc::continuous("fine", "FINE", 0.0, 50.0, Curve::Linear, Unit::Cents, 0.0),
    // the default (0) is fine; only the last choice is broken
    ParamDesc::stepped("model", "MODEL", &["A", "B", "C", "D"], 0),
];
static STEP_PAGES: [PageDesc; 1] = [PageDesc {
    title: "MAIN",
    params: &[0, 1, 2],
}];
static DUP_PARAMS: [ParamDesc; 2] = [
    ParamDesc::continuous("tone", "TONE", 200.0, 8000.0, Curve::Exp, Unit::Hz, 2000.0),
    ParamDesc::continuous("tone", "FINE", 0.0, 50.0, Curve::Linear, Unit::Cents, 0.0),
];
static PAGES: [PageDesc; 1] = [PageDesc {
    title: "MAIN",
    params: &[0, 1],
}];

const fn desc(id: &'static str, env: EnvPolicy, params: &'static [ParamDesc]) -> ModuleDesc {
    ModuleDesc {
        about: "",
        id,
        name: "TEST",
        kind: Kind::Voiced {
            spec: VoiceSpec {
                max_voices: 4,
                default_voices: 4,
                env,
            },
            keys: KeyLayout::Isomorphic,
        },
        params,
        pages: &PAGES,
        action: None,
        presets: &[],
        telemetry: &[],
    }
}
static HOST_DESC: ModuleDesc = desc("host", EnvPolicy::Host, &PARAMS);
static OWN_DESC: ModuleDesc = desc("own", EnvPolicy::Own, &PARAMS);
static STEP_DESC: ModuleDesc = ModuleDesc {
    pages: &STEP_PAGES,
    ..desc("step", EnvPolicy::Host, &STEP_PARAMS)
};
static DUP_DESC: ModuleDesc = desc("dup", EnvPolicy::Host, &DUP_PARAMS);

struct V<const F: u8> {
    ph: f32,
    lp: f32,
    own: f32,
    calls: f32,
    n: u32,
}

impl<const F: u8> Voice for V<F> {
    fn start(&mut self, _n: &VoiceStart, _c: &VoiceCtx) {
        self.own = 1.0;
    }
    fn process(&mut self, ctx: &VoiceCtx, out: &mut Stereo, _t: &mut Telemetry) -> VoiceStatus {
        let tone = if F == DEAD_PARAM {
            2000.0
        } else {
            ctx.params.get(0)
        };
        let fine = ctx.params.get(1);
        let mut wobble = 0.0;
        if F == SPLIT_DEPENDENT {
            self.calls += 1.0; // an LFO stepped once per call, not per frame
            wobble = 4.0 * (self.calls * 0.7).sin();
        }
        let a = (1.0 - (-std::f32::consts::TAU * tone.min(20000.0) / 48000.0).exp()).min(1.0);
        let gain = match F {
            LOUD => 6.0,
            SILENT => 0.0003,
            _ => 0.25,
        };
        for i in 0..ctx.frames {
            self.n += 1;
            if F == PANIC && self.n > 100 {
                let v: Vec<f32> = Vec::new();
                let _ = std::hint::black_box(v[3]);
            }
            // pitch is a ramp in semitones (glide): read it per frame
            let midi = ctx.pitch.at(i, ctx.frames) + fine / 100.0 + wobble;
            let hz = 440.0 * ((midi - 69.0) / 12.0).exp2();
            self.ph = (self.ph + hz / 48000.0).fract();
            self.lp += a * ((self.ph * 2.0 - 1.0) - self.lp);
            let mut y = self.lp * gain;
            if F == NAN && tone > 6000.0 {
                y = (tone - 6000.0).ln() * 0.0 + (-1.0f32).sqrt(); // sqrt of a negative
            }
            let choice = if ctx.params.values.len() > 2 {
                ctx.params.index(2)
            } else {
                0
            };
            if F == CHOICE_NAN && choice == 1 {
                y = (-1.0f32).sqrt();
            }
            if F == CHOICE_LOUD && choice == 2 {
                y *= 12.0;
            }
            if F == DENORMAL {
                y = f32::MIN_POSITIVE * 0.25; // a subnormal left over from a decaying feedback path
            }
            if F == HOG {
                let mut acc = y;
                for k in 0..120 {
                    acc = (acc + k as f32).sin();
                }
                y += acc * 1e-9;
            }
            if F == OWN_GOOD || F == HANG {
                if ctx.gate || F == HANG {
                    self.own = if F == HANG { self.own * 0.9999 } else { 1.0 };
                } else {
                    self.own *= 0.999;
                }
                y *= self.own;
            }
            out.l[i] += y;
            out.r[i] += y;
        }
        if (F == ALLOC)
            || (F == CHOICE_ALLOC && ctx.params.values.len() > 2 && ctx.params.index(2) == 1)
        {
            let v = vec![0.0f32; 16];
            std::hint::black_box(&v);
        }
        if F == OWN_GOOD && !ctx.gate && self.own < 1e-4 {
            return VoiceStatus::Done;
        }
        VoiceStatus::Active
    }
    fn reset(&mut self) {
        self.ph = 0.0;
        self.lp = 0.0;
        self.n = 0;
    }
}

struct ViewT<const F: u8>;
impl<const F: u8> View for ViewT<F> {
    fn draw(&mut self, ctx: &ViewCtx, canvas: &mut dyn Canvas) {
        match F {
            VIEW_BLANK => {}
            VIEW_PANIC => {
                let w = std::hint::black_box(canvas.size().0);
                assert!(w >= 10, "canvas too small");
                canvas.text(w - 10, 0, "x", 1.0);
            }
            VIEW_STATIC => canvas.text(0, 0, "STATIC", 1.0),
            _ => {
                canvas.text(0, 0, "TEST", 0.5);
                for (i, v) in ctx.host.voices.iter().enumerate() {
                    if v.active {
                        canvas.dot(4 * i as i32, (v.pitch as i32 - 40).max(0), v.env);
                    }
                }
                canvas.dot(0, 0, ctx.params[0] / 8000.0);
            }
        }
    }
}

fn create<const F: u8>(_c: &InitCtx) -> ModuleInstance {
    ModuleInstance::Voiced(
        (0..4)
            .map(|_| {
                Box::new(V::<F> {
                    ph: 0.0,
                    lp: 0.0,
                    own: 1.0,
                    calls: 0.0,
                    n: 0,
                }) as Box<dyn Voice>
            })
            .collect(),
    )
}
fn mk_view<const F: u8>() -> Box<dyn View> {
    Box::new(ViewT::<F>)
}

fn entry<const F: u8>(d: &'static ModuleDesc) -> &'static ModuleEntry {
    Box::leak(Box::new(ModuleEntry {
        desc: d,
        create: create::<F>,
        view: mk_view::<F>,
    }))
}

fn bites(c: Check, word: &str) {
    println!(
        "[{}] {:?}: {}\n    -> {}",
        c.name, c.status, c.summary, c.fix
    );
    assert_eq!(c.status, Status::Fail, "{c:?}");
    let text = format!("{} {}", c.summary, c.fix).to_lowercase();
    assert!(
        text.contains(word),
        "message should mention {word:?}: {c:?}"
    );
    assert!(!c.fix.is_empty(), "failure without advice: {c:?}");
}

#[test]
fn the_control_module_passes_everything() {
    let rep = run(entry::<GOOD>(&HOST_DESC), &Options { out_dir: None });
    assert!(rep.failures().is_empty(), "{}", rep.render());
    let rep = run(entry::<OWN_GOOD>(&OWN_DESC), &Options { out_dir: None });
    assert!(rep.failures().is_empty(), "{}", rep.render());
}

#[test]
fn nan_is_caught() {
    bites(checks::output(entry::<NAN>(&HOST_DESC)), "nan");
}

// The harness renders with flush-to-zero like the audio thread (`rig::new_engine`), so on
// aarch64 a subnormal cannot survive the host's gain stage: there is nothing to catch (and
// nothing to pay for). Where `enable_ftz` is a no-op the check bites.
#[cfg(not(target_arch = "aarch64"))]
#[test]
fn denormals_are_caught() {
    bites(checks::output(entry::<DENORMAL>(&HOST_DESC)), "denormal");
}

#[test]
fn a_broken_stepped_choice_is_caught_and_named() {
    // choice B of MODEL makes NaN; the defaults (A) are clean, so only the sweep finds it
    bites(checks::output(entry::<CHOICE_NAN>(&STEP_DESC)), "model = b");
    bites(
        checks::output(entry::<CHOICE_LOUD>(&STEP_DESC)),
        "model = c",
    );
    bites(
        checks::realtime(entry::<CHOICE_ALLOC>(&STEP_DESC)),
        "stepped",
    );
    let ok = checks::output(entry::<GOOD>(&STEP_DESC));
    assert_eq!(ok.status, Status::Pass, "{ok:?}");
    assert!(ok.summary.contains("4 stepped choices"), "{ok:?}");
}

#[test]
fn allocation_is_caught() {
    bites(checks::realtime(entry::<ALLOC>(&HOST_DESC)), "allocat");
}

#[test]
fn a_dead_param_is_caught_and_named() {
    let c = checks::params(entry::<DEAD_PARAM>(&HOST_DESC));
    bites(c.clone(), "tone");
    assert!(c.summary.contains("index 0"), "{c:?}");
}

#[test]
fn a_hanging_voice_is_caught() {
    bites(checks::release(entry::<HANG>(&OWN_DESC)), "hanging");
}

#[test]
fn chunk_dependence_is_caught() {
    let c = checks::chunks(entry::<SPLIT_DEPENDENT>(&HOST_DESC));
    bites(c.clone(), "split");
    // the message names the nearest note event and a hint
    assert!(c.summary.contains("nearest event: note-on id 1"), "{c:?}");
    assert!(c.fix.contains("per-call counters"), "{c:?}");
}

#[test]
fn a_blown_up_level_is_caught() {
    bites(checks::output(entry::<LOUD>(&HOST_DESC)), "clip");
}

#[test]
fn silence_is_caught() {
    bites(checks::output(entry::<SILENT>(&HOST_DESC)), "silent");
}

#[test]
fn a_cpu_hog_is_caught() {
    bites(checks::cpu(entry::<HOG>(&HOST_DESC)), "voice");
}

#[test]
fn a_panic_in_dsp_is_reported_not_fatal() {
    let c = oqo_harness::guarded("output", || checks::output(entry::<PANIC>(&HOST_DESC)));
    bites(c, "panicked");
}

#[test]
fn a_bad_descriptor_stops_the_run_with_a_clear_message() {
    let rep = run(entry::<GOOD>(&DUP_DESC), &Options { out_dir: None });
    let c = rep.check("descriptor").unwrap().clone();
    bites(c, "duplicate");
    assert_eq!(rep.check("output").unwrap().status, Status::Skip);
}

#[test]
fn view_problems_are_caught() {
    bites(
        view::check(entry::<VIEW_PANIC>(&HOST_DESC), None).0,
        "panicked",
    );
    bites(
        view::check(entry::<VIEW_BLANK>(&HOST_DESC), None).0,
        "empty",
    );
    let (c, _) = view::check(entry::<VIEW_STATIC>(&HOST_DESC), None);
    assert_eq!(c.status, Status::Warn, "{c:?}");
    let (c, _) = view::check(entry::<GOOD>(&HOST_DESC), None);
    assert_eq!(c.status, Status::Pass, "{c:?}");
}
