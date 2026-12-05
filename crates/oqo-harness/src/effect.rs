//! Checks for effect modules. An effect is audio in, audio out, in place: most checks drive
//! the module directly with a known stereo input and exact control of the params, the
//! tempo and how each 64-frame cell is cut. The real-time, view and demo checks run it
//! inside the real engine (a saw into the slot the effect declares), as the app would,
//! including the live swap that puts it there.

use crate::alloc;
use crate::rig::SR;
use crate::view::Rec;
use crate::{Check, Status, guarded};
use oqo::demo::Builder;
use oqo::replay::{self, Options};
use oqo::{Track, ui};
use oqo_engine::analysis;
use oqo_gfx::{Renderer, headless_device, write_png};
use oqo_io::Key;
use oqo_module::*;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Cost budget: percent of one core at 48 kHz, stereo.
pub const CPU_PCT: f64 = 2.0;
/// Largest difference allowed between cutting the cells up in different ways.
pub const CHUNK_TOL: f32 = 1e-6;
/// At default params the tail must be below this (linear, against a 0.5 input) after
/// [`TAIL_S`] seconds.
pub const TAIL_FLOOR: f32 = 1e-4;
pub const TAIL_S: f32 = 8.0;
/// Output must stay within this.
pub const MAX_OUT: f32 = 8.0;

const CELL: usize = MAX_BLOCK;

fn slot_index(desc: &ModuleDesc) -> usize {
    match desc.kind {
        Kind::Effect {
            slot: EffectSlot::Colour,
        } => 0,
        Kind::Effect {
            slot: EffectSlot::Space,
        } => 1,
        _ => 2,
    }
}

// ------------------------------------------------------------------ the direct driver

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Input {
    /// A decaying stereo saw pair, then a noise burst: something with level, highs and gaps.
    Tone,
    /// One impulse of 0.5 on both channels at this frame, silence otherwise.
    Impulse(usize),
    /// The tone for the first 0.3 s, silence after (for tails).
    Burst,
    Silence,
}

#[derive(Clone, Debug)]
pub struct Run {
    pub norms: Vec<f32>,
    /// If set, the params move in a straight line from `norms` to these over the run (so
    /// every cell has a slope: a module that does not use `ramp.at` shows up in `chunks`).
    pub sweep_to: Option<Vec<f32>>,
    pub bpm: f32,
    pub secs: f32,
    pub input: Input,
    /// Frames per `process` call within a cell (they sum to 64).
    pub split: Vec<usize>,
    pub seed: u64,
}

impl Run {
    pub fn new(desc: &ModuleDesc) -> Self {
        Run {
            norms: desc.params.iter().map(ParamDesc::default_norm).collect(),
            sweep_to: None,
            bpm: 120.0,
            secs: 4.0,
            input: Input::Tone,
            split: vec![CELL],
            seed: 42,
        }
    }
    fn with(&self, f: impl FnOnce(&mut Run)) -> Run {
        let mut r = self.clone();
        f(&mut r);
        r
    }
}

pub fn input_at(kind: Input, i: usize) -> (f32, f32) {
    let t = i as f32 / SR;
    match kind {
        Input::Silence => (0.0, 0.0),
        Input::Impulse(at) => {
            if i == at {
                (0.5, 0.5)
            } else {
                (0.0, 0.0)
            }
        }
        Input::Tone | Input::Burst => {
            let env = (-t * 8.0).exp();
            let saw = |hz: f32| 2.0 * (t * hz).fract() - 1.0;
            let mut l = 0.5 * env * saw(220.0);
            let mut r = 0.5 * env * saw(331.0);
            if kind == Input::Tone && (1.0..1.05).contains(&t) {
                // a noise burst (deterministic hash of the frame index)
                let h = |k: u32| {
                    let mut x = k.wrapping_mul(0x9E37_79B9) ^ 0x85EB_CA6B;
                    x ^= x >> 15;
                    x = x.wrapping_mul(0x2C1B_3C6D);
                    x ^= x >> 12;
                    (x as f32 / u32::MAX as f32) * 2.0 - 1.0
                };
                l += 0.4 * h(i as u32);
                r += 0.4 * h(i as u32 ^ 0xABCD);
            }
            if kind == Input::Burst && t > 0.3 {
                (l, r) = (0.0, 0.0);
            }
            (l, r)
        }
    }
}

pub struct Out {
    pub l: Vec<f32>,
    pub r: Vec<f32>,
    pub finite_tel: bool,
    /// Frames at which `silent()` was true at the end of a call (every call).
    pub silent_at: Vec<usize>,
}

pub fn drive(entry: &ModuleEntry, run: &Run) -> Result<Out, String> {
    let ModuleInstance::Effect(mut fx) = (entry.create)(&InitCtx {
        sample_rate: SR,
        seed: run.seed,
    }) else {
        return Err(format!(
            "{}: create() did not return an effect",
            entry.desc.id
        ));
    };
    let d = entry.desc;
    let n = (run.secs * SR) as usize / CELL * CELL;
    let cells = n / CELL;
    let plain = |norms: &[f32]| -> Vec<f32> {
        d.params
            .iter()
            .zip(norms)
            .map(|(p, &x)| p.to_plain(x))
            .collect()
    };
    let norm_at = |c: usize| -> Vec<f32> {
        match &run.sweep_to {
            Some(to) => run
                .norms
                .iter()
                .zip(to)
                .map(|(a, b)| a + (b - a) * (c as f32 / cells.max(1) as f32))
                .collect(),
            None => run.norms.clone(),
        }
    };
    let scale = Scale {
        base: 48,
        mask: 0xfff,
    };
    let fpb = 60.0 / run.bpm as f64 * SR as f64;
    let mut tel = Telemetry::default();
    let (mut ol, mut or) = (Vec::with_capacity(n), Vec::with_capacity(n));
    let mut silent_at = Vec::new();
    let mut finite_tel = true;
    let mut prev = plain(&norm_at(0));
    for c in 0..cells {
        let cur = plain(&norm_at(c + 1));
        let mut at = 0usize;
        for &frames in &run.split {
            let ramps: Vec<Ramp> = prev
                .iter()
                .zip(&cur)
                .zip(d.params.iter())
                .map(|((&a, &b), p)| {
                    // as the host does: continuous params are a line over the cell, stepped
                    // ones jump at the cell start
                    if run.sweep_to.is_some() && !matches!(p.kind, ParamKind::Stepped { .. }) {
                        Ramp::cell_slice(a, b, at, frames, CELL)
                    } else {
                        Ramp::flat(b)
                    }
                })
                .collect();
            let t = c * CELL + at;
            let tp = Transport {
                sample_pos: t as u64,
                beat: t as f64 / fpb,
                tempo_bpm: run.bpm,
                playing: true,
                beats_per_bar: 4,
            };
            let ctx = ProcessCtx {
                frames,
                sample_rate: SR,
                transport: &tp,
                scale: &scale,
            };
            let (mut l, mut r): (Vec<f32>, Vec<f32>) =
                (0..frames).map(|i| input_at(run.input, t + i)).unzip();
            fx.process(
                &ctx,
                &ParamBlock { values: &ramps },
                &[],
                &mut Stereo {
                    l: &mut l,
                    r: &mut r,
                },
                &mut tel,
            );
            ol.extend_from_slice(&l);
            or.extend_from_slice(&r);
            at += frames;
        }
        prev = cur;
        finite_tel &= tel.words.iter().all(|w| w.is_finite());
        if fx.silent() {
            silent_at.push((c + 1) * CELL);
        }
    }
    Ok(Out {
        l: ol,
        r: or,
        finite_tel,
        silent_at,
    })
}

fn fail_start(name: &'static str, e: String) -> Check {
    Check::fail(name, e, "The host could not start the module.")
}

/// Defaults, every param all-0 / all-1 / all-0.5, every choice of every stepped param,
/// at a few tempos.
fn contexts(desc: &ModuleDesc) -> Vec<(String, Run)> {
    let base = Run::new(desc);
    let mut v = vec![("defaults".to_string(), base.clone())];
    for (name, n) in [
        ("all params 0", 0.0),
        ("all params 1", 1.0),
        ("all 0.5", 0.5),
    ] {
        v.push((
            name.to_string(),
            base.with(|r| r.norms.iter_mut().for_each(|x| *x = n)),
        ));
    }
    for (i, p) in desc.params.iter().enumerate() {
        if let ParamKind::Stepped { labels } = p.kind {
            for (k, l) in labels.iter().enumerate() {
                v.push((
                    format!("{} = {l}", p.name),
                    base.with(|r| r.norms[i] = p.to_norm(k as f32)),
                ));
            }
        }
    }
    for bpm in [40.0, 240.0] {
        v.push((format!("{bpm:.0} bpm"), base.with(|r| r.bpm = bpm)));
    }
    v.push((
        "params sweeping".into(),
        base.with(|r| {
            r.sweep_to = Some(r.norms.iter().map(|x| 1.0 - x).collect());
        }),
    ));
    v
}

fn peak(x: &[f32]) -> f32 {
    x.iter().fold(0.0f32, |m, v| m.max(v.abs()))
}

// ------------------------------------------------------------------ checks

pub fn output(entry: &'static ModuleEntry) -> Check {
    let mut n = 0;
    let ctxs = contexts(entry.desc);
    for (name, run) in &ctxs {
        let out = match drive(entry, run) {
            Ok(o) => o,
            Err(e) => return fail_start("output", e),
        };
        n += out.l.len();
        if !out.finite_tel {
            return Check::fail(
                "output",
                format!("{name}: a telemetry word is NaN or infinite"),
                "Telemetry words are plain f32 the view reads: keep them finite.",
            );
        }
        for (ch, x) in [("left", &out.l), ("right", &out.r)] {
            let st = analysis::stats(x);
            if st.nan > 0 || st.peak > MAX_OUT || st.peak.is_nan() {
                return Check::fail(
                    "output",
                    format!(
                        "{name}: {ch} has {} NaN/inf samples, peak {:.2} (limit {MAX_OUT})",
                        st.nan, st.peak
                    ),
                    "Effects must stay finite and within ±8 for any params: clamp the feedback/gain \
                     (a loop gain of 1 or more rings forever), guard divisions and logs of 0.",
                );
            }
            if st.denormal > 0 {
                return Check::fail(
                    "output",
                    format!("{name}: {ch} has {} denormal samples", st.denormal),
                    "Denormals cost 100x the CPU on some machines: flush tiny state to 0 (`if x.abs() < 1e-20 { x = 0.0 }`) \
                     at the end of `process`.",
                );
            }
        }
    }
    // silence in must be silence out (no self-noise, no DC)
    let silent = Run::new(entry.desc).with(|r| {
        r.input = Input::Silence;
        r.secs = 1.0;
    });
    match drive(entry, &silent) {
        Ok(o) if peak(&o.l).max(peak(&o.r)) > 1e-6 => {
            return Check::fail(
                "output",
                format!(
                    "silent input gives output up to {:.2e}",
                    peak(&o.l).max(peak(&o.r))
                ),
                "An effect with nothing going in must output nothing: remove the DC offset or noise it adds, \
                 or reset state in `create`.",
            );
        }
        Err(e) => return fail_start("output", e),
        _ => {}
    }
    Check::pass(
        "output",
        format!(
            "{n} frames over {} scenarios: finite, within ±{MAX_OUT}, no denormals; silence in is silence out",
            ctxs.len()
        ),
    )
}

pub fn bypass(entry: &'static ModuleEntry) -> Check {
    let d = entry.desc;
    let Some(i) = d.params.iter().position(|p| p.id == "mix") else {
        return Check::pass(
            "bypass",
            "no `mix` param: nothing to check (a dry/wet effect names it `mix`)",
        );
    };
    let run = Run::new(d).with(|r| r.norms[i] = 0.0);
    let out = match drive(entry, &run) {
        Ok(o) => o,
        Err(e) => return fail_start("bypass", e),
    };
    let mut worst = 0.0f32;
    for k in 0..out.l.len() {
        let (l, r) = input_at(run.input, k);
        worst = worst.max((out.l[k] - l).abs()).max((out.r[k] - r).abs());
    }
    if worst > 1e-6 {
        return Check::fail(
            "bypass",
            format!("with MIX at 0 the output differs from the input by up to {worst:.2e}"),
            "MIX at 0 must be the dry signal, exactly: `dry + (wet - dry) * mix`, no filter or gain on the dry path.",
        );
    }
    Check::pass("bypass", format!("MIX at 0 is the input, to {worst:.1e}"))
}

pub fn latency(entry: &'static ModuleEntry) -> Check {
    let at = 480;
    let run = Run::new(entry.desc).with(|r| {
        r.input = Input::Impulse(at);
        r.secs = 0.5;
    });
    let out = match drive(entry, &run) {
        Ok(o) => o,
        Err(e) => return fail_start("latency", e),
    };
    let first = (0..out.l.len()).find(|&i| out.l[i].abs().max(out.r[i].abs()) > 1e-4);
    match first {
        Some(i) if i == at => Check::pass(
            "latency",
            "an impulse comes out on the frame it went in (0 samples)",
        ),
        Some(i) => Check::fail(
            "latency",
            format!(
                "an impulse at frame {at} first shows at frame {i}: {} samples of latency",
                i as i64 - at as i64
            ),
            "Effects have zero latency in v1 (no lookahead, no block delay): the host does not compensate. \
             The dry path (and the first sample of the wet one) must be in the same frame.",
        ),
        None => Check::fail(
            "latency",
            "an impulse of 0.5 produced no output at all at default params",
            "At defaults the effect should pass the signal (mix > 0); check the dry path.",
        ),
    }
}

pub fn params(entry: &'static ModuleEntry) -> Check {
    let d = entry.desc;
    let ctxs = contexts(d);
    let mut dead = Vec::new();
    for (i, p) in d.params.iter().enumerate() {
        let mut alive = false;
        for (_, base) in ctxs.iter().filter(|(n, _)| {
            n == "defaults"
                || d.params
                    .iter()
                    .any(|q| matches!(q.kind, ParamKind::Stepped { .. }) && n.starts_with(q.name))
        }) {
            let outs: Vec<Vec<f32>> = [0.0f32, 0.5, 1.0]
                .iter()
                .filter_map(|&n| {
                    drive(entry, &base.with(|r| r.norms[i] = n))
                        .ok()
                        .map(|o| o.l)
                })
                .collect();
            let moved = outs.iter().enumerate().any(|(a, x)| {
                outs[a + 1..].iter().any(|y| {
                    x.iter()
                        .zip(y)
                        .map(|(p, q)| (p - q).abs())
                        .fold(0.0, f32::max)
                        > 1e-3
                })
            });
            if moved {
                alive = true;
                break;
            }
        }
        if !alive {
            dead.push(p.name);
        }
    }
    if !dead.is_empty() {
        return Check::fail(
            "params",
            format!(
                "{} change nothing about the output at any setting of the others",
                dead.join(", ")
            ),
            "Every strip must do something audible. Wire the param into `process` (`params.get(i)` / `ramp(i)`, \
             `params.index(i)` for stepped), or remove it.",
        );
    }
    Check::pass(
        "params",
        format!(
            "all {} params change the output (in at least one mode)",
            d.params.len()
        ),
    )
}

pub fn tail(entry: &'static ModuleEntry) -> Check {
    let run = Run::new(entry.desc).with(|r| {
        r.input = Input::Burst;
        r.secs = TAIL_S + 2.0;
    });
    let out = match drive(entry, &run) {
        Ok(o) => o,
        Err(e) => return fail_start("tail", e),
    };
    let n = out.l.len();
    let last = (n as f32 - SR) as usize;
    let end = peak(&out.l[last..]).max(peak(&out.r[last..]));
    let sec = |a: f32, b: f32| {
        let (a, b) = ((a * SR) as usize, (b * SR) as usize);
        peak(&out.l[a..b]).max(peak(&out.r[a..b]))
    };
    let summary = format!(
        "after a 0.3 s burst at default params the output peaks {:.3} (0.3-1 s), {:.1e} (4-5 s), {:.1e} in the last second (need < {TAIL_FLOOR:.0e})",
        sec(0.3, 1.0),
        sec(4.0, 5.0),
        end
    );
    if end > TAIL_FLOOR {
        return Check::fail(
            "tail",
            summary,
            "At default params the tail must die away within 10 s (feedback < 1 with margin, a limit on the loop). \
             A tail that never ends keeps the host processing the effect forever.",
        );
    }
    // `silent()` must tell the truth: from the moment it says so, silence in gives silence out
    if let Some(&at) = out.silent_at.first() {
        let after = peak(&out.l[at..]).max(peak(&out.r[at..]));
        if after > TAIL_FLOOR {
            return Check::fail(
                "tail",
                format!(
                    "silent() was true from frame {at} ({:.2} s) but the output still reaches {after:.1e} after it",
                    at as f32 / SR
                ),
                "`silent()` is the host's licence to skip `process` on silent input: it must stay false while the \
                 effect still holds anything audible (an echo in the delay line, a ringing filter).",
            );
        }
        return Check::pass(
            "tail",
            format!(
                "{summary}; silent() turns true at {:.2} s, after the tail is gone",
                at as f32 / SR
            ),
        );
    }
    if matches!(entry.desc.kind, Kind::Effect { .. }) {
        return Check {
            status: Status::Warn,
            fix: "`silent()` never turned true even though the tail is gone: the host keeps running this effect on silence. \
                  Implement `Effect::silent` (cheap: a level estimate under -100 dB and any delay line played out)."
                .into(),
            ..Check::pass("tail", summary)
        };
    }
    Check::pass("tail", summary)
}

pub fn chunks(entry: &'static ModuleEntry) -> Check {
    let splits: [&[usize]; 5] = [&[1; 64], &[37, 27], &[7, 57], &[32, 32], &[63, 1]];
    let mut n = 0;
    for (name, run) in contexts(entry.desc) {
        let run = run.with(|r| r.secs = 2.0);
        let reference = match drive(entry, &run) {
            Ok(o) => o,
            Err(e) => return fail_start("chunks", e),
        };
        for split in splits {
            let cut = match drive(entry, &run.with(|r| r.split = split.to_vec())) {
                Ok(o) => o,
                Err(e) => return fail_start("chunks", e),
            };
            n += cut.l.len();
            let worst = reference
                .l
                .iter()
                .zip(&cut.l)
                .chain(reference.r.iter().zip(&cut.r))
                .map(|(a, b)| (a - b).abs())
                .fold(0.0f32, f32::max);
            if worst > CHUNK_TOL {
                let i = reference
                    .l
                    .iter()
                    .zip(&cut.l)
                    .position(|(a, b)| (a - b).abs() > CHUNK_TOL)
                    .unwrap_or(0);
                return Check::fail(
                    "chunks",
                    format!(
                        "{name}: output differs by up to {worst:.2e} (first at frame {i}) when the same audio arrives in pieces of {split:?} instead of 64"
                    ),
                    "`process` takes any 1..=64 frames: loop over `ctx.frames`, advance all state per sample, and read \
                     params per frame with `params.ramp(i).at(k, n)` (not `.to`/`get`, which depend on where the host cut). \
                     Anything per block (a coefficient from `get`) makes the sound depend on the cuts.",
                );
            }
        }
    }
    Check::pass(
        "chunks",
        format!(
            "{n} frames: identical to {CHUNK_TOL:.0e} when cut into 64 x 1, 37+27, 7+57, 32+32, 63+1 (incl. params sweeping)"
        ),
    )
}

pub fn determinism(entry: &'static ModuleEntry) -> Check {
    for (name, run) in contexts(entry.desc) {
        let run = run.with(|r| r.secs = 2.0);
        match (drive(entry, &run), drive(entry, &run)) {
            (Ok(a), Ok(b)) => {
                if let Some(i) = (0..a.l.len()).find(|&i| {
                    a.l[i].to_bits() != b.l[i].to_bits() || a.r[i].to_bits() != b.r[i].to_bits()
                }) {
                    return Check::fail(
                        "determinism",
                        format!(
                            "{name}: two fresh instances with the same seed differ at frame {i}"
                        ),
                        "Replays must be exact: no wall clock, no global/static state, no HashMap order. All randomness \
                         comes from `InitCtx.seed`.",
                    );
                }
            }
            (Err(e), _) | (_, Err(e)) => return fail_start("determinism", e),
        }
    }
    Check::pass(
        "determinism",
        "two fresh instances with the same seed agree bit for bit in every scenario",
    )
}

/// The saw with the effect in the slot it declares.
fn track(entry: &'static ModuleEntry) -> Track {
    let saw = oqo_modules::find("saw").expect("the saw is registered");
    let mut fx = [None; 3];
    fx[slot_index(entry.desc)] = Some(entry);
    Track::new(saw).with_fx(fx)
}

fn empty_track(entry: &'static ModuleEntry) -> Track {
    let _ = entry;
    Track::new(oqo_modules::find("saw").expect("the saw is registered"))
}

fn fx_slot(desc: &ModuleDesc) -> Slot {
    [Slot::Colour, Slot::Space, Slot::Master][slot_index(desc)]
}

fn note(engine: &mut oqo_engine::Engine, id: u64, degree: i16, at: u64, on: bool) {
    engine.push_command(Command::Note {
        track: 0,
        msg: if on {
            NoteMsg::On {
                id: NoteId(id),
                degree,
                chroma: 0,
                velocity: 1.0,
                mods: Mods::default(),
            }
        } else {
            NoteMsg::Off { id: NoteId(id) }
        },
        at: Some(at),
    });
}

pub fn realtime(entry: &'static ModuleEntry) -> Check {
    if !alloc::installed() {
        return Check::fail(
            "realtime",
            "the counting allocator is not installed in this binary",
            "Add `#[global_allocator] static A: oqo_harness::alloc::CountingAlloc = \
             oqo_harness::alloc::CountingAlloc;` to the test/bin that calls the harness.",
        );
    }
    let d = entry.desc;
    let slot = fx_slot(d);
    let mut total = (0usize, 0usize);
    for norm in [None, Some(0.0), Some(1.0)] {
        // the engine starts empty; the effect arrives by a live swap, inside the guard
        let (mut engine, _sh) = match empty_track(entry).engine(SR) {
            Ok(e) => e,
            Err(e) => return fail_start("realtime", e),
        };
        note(&mut engine, 1, 0, 0, true);
        note(&mut engine, 2, 3, 30_000, true);
        let module = (entry.create)(&InitCtx {
            sample_rate: SR,
            seed: 1,
        });
        let mut norms = [0.0; MAX_SWAP_PARAMS];
        for (i, p) in d.params.iter().enumerate() {
            norms[i] = norm.unwrap_or(p.default_norm());
        }
        let mut cmds = vec![Command::Swap {
            track: 0,
            slot,
            desc: d,
            module,
            params_norm: norms,
            at: Some(2_000),
        }];
        // params moved mid-run, a click, a tempo change, then the module swapped out again
        for (i, p) in d.params.iter().enumerate() {
            cmds.push(Command::SetParam {
                addr: ParamAddr {
                    track: 0,
                    slot,
                    param: i as u16,
                },
                norm: 1.0 - norm.unwrap_or(p.default_norm()),
                at: Some(40_000 + 50 * i as u64),
            });
        }
        for phase in [ActionPhase::Press, ActionPhase::Release] {
            cmds.push(Command::Action {
                track: 0,
                slot,
                phase,
                at: Some(50_000),
            });
        }
        cmds.push(Command::SetTempo { bpm: 77.0 });
        cmds.push(Command::Clear {
            track: 0,
            slot,
            at: Some(100_000),
        });
        let mut cmds = cmds.into_iter();
        let ((), n, bytes) = alloc::count(|| {
            for c in cmds.by_ref() {
                engine.push_command(c);
            }
            let (mut l, mut r) = ([0.0f32; 64], [0.0f32; 64]);
            for _ in 0..(3 * SR as usize) / 64 {
                engine.process(&mut l, &mut r);
            }
        });
        drop(cmds);
        let mut retired = 0;
        while let Some(rep) = engine.poll_reply() {
            retired += matches!(rep, Reply::Retired(_)) as usize;
        }
        if retired != 1 {
            return Check::fail(
                "realtime",
                format!(
                    "the engine handed back {retired} modules after swapping the effect out (expected 1)"
                ),
                "harness bug: the effect was not swapped in and out",
            );
        }
        total.0 += n;
        total.1 += bytes;
    }
    if total.0 > 0 {
        return Check::fail(
            "realtime",
            format!(
                "{} allocations/frees ({} bytes) inside process/reset/the swap",
                total.0, total.1
            ),
            "The audio thread must not allocate or free. Typical culprits: Vec::new/push/collect/clone, Box::new, \
             format!, dropping a Vec. Size delay lines and tables in create() and use fixed storage in your struct.",
        );
    }
    Check::pass(
        "realtime",
        "no allocation or free while the effect is swapped in, played (3 param settings, params moved, a click, a tempo change) and swapped out",
    )
}

pub fn cpu(entry: &'static ModuleEntry) -> Check {
    let run = Run::new(entry.desc).with(|r| r.secs = 6.0);
    let mut best = f64::MAX;
    for _ in 0..3 {
        let t = Instant::now();
        let out = match drive(entry, &run) {
            Ok(o) => o,
            Err(e) => return fail_start("cpu", e),
        };
        std::hint::black_box(&out.l);
        best = best.min(t.elapsed().as_secs_f64());
    }
    // the driver also builds the input and the ramps: the figure is an upper bound
    let pct = best / run.secs as f64 * 100.0;
    let summary = format!(
        "{pct:.3}% of a core at 48 kHz stereo, budget {CPU_PCT}% (includes the harness's input generation)"
    );
    if pct > CPU_PCT {
        return Check::fail(
            "cpu",
            summary,
            "Too slow for a slot that is always running. Avoid per-sample transcendental functions you can update per block \
             from `ctx`-independent values, and loops over the delay line.",
        );
    }
    Check::pass("cpu", summary)
}

// ------------------------------------------------------------------ view

/// File stems of the PNGs (`view-<name>.png`) and what they show.
pub fn caption(stem: &str) -> Option<&'static str> {
    Some(match stem {
        "fx-empty" => "the slot before the effect is loaded: the blank page (= loads a module)",
        "fx-page-a" => "the effect's page in the app with a saw note held, params at defaults",
        "fx-page-b" => "the same page after a strip was dragged: the picture must have moved",
        _ => return None,
    })
}

fn stage_ink(scene: &oqo_gfx::scene::Scene) -> (usize, Vec<(char, u8)>) {
    let (x0, y0, w, h) = ui::STAGE;
    let mut sig = Vec::new();
    let mut ink = 0;
    for y in y0..y0 + h {
        for x in x0..x0 + w {
            let c = scene.cells[y * oqo_gfx::scene::COLS + x];
            ink += (c.dots != 0 || (c.ch != ' ' && c.ch != '\0' && c.glyph > 0.0)) as usize;
            sig.push((c.ch, c.dots));
        }
    }
    (ink, sig)
}

fn scene_clone(s: &oqo_gfx::scene::Scene) -> oqo_gfx::scene::Scene {
    oqo_gfx::scene::Scene {
        cells: s.cells.clone(),
        mode: s.mode,
        pulse: s.pulse,
    }
}

pub fn view(entry: &'static ModuleEntry, out_dir: Option<&Path>) -> (Check, Vec<PathBuf>) {
    let mut files = Vec::new();
    let c = guarded("view", || {
        let d = entry.desc;
        let plain: Vec<f32> = d.params.iter().map(|p| p.default).collect();
        let host = HostTelemetry {
            tempo_bpm: 120.0,
            ..Default::default()
        };
        let mut v = (entry.view)();
        for (w, h) in [(92, 9), (30, 4), (8, 3), (3, 1), (1, 1), (0, 0), (200, 60)] {
            for (label, words) in [("idle", 0.0f32), ("busy", 0.5), ("wild", -3.0)] {
                let tel = Telemetry {
                    words: [words; TELEMETRY_WORDS],
                };
                let ctx = ViewCtx {
                    params: &plain,
                    telemetry: &tel,
                    host: &host,
                    time: 1.0,
                    dt: 0.016,
                };
                let mut rec = Rec {
                    w,
                    h,
                    ..Default::default()
                };
                if catch_unwind(AssertUnwindSafe(|| v.draw(&ctx, &mut rec))).is_err() {
                    return Check::fail(
                        "view",
                        format!("View::draw panicked on a {w}x{h} canvas ({label} telemetry)"),
                        "Guard small canvases (`if w < 8 || h < 3 { return }`), avoid unwrap, division by zero and \
                         `usize` subtraction that can underflow, and index telemetry/params only within their length.",
                    );
                }
                if rec.bad_level {
                    return Check::fail(
                        "view",
                        format!("View::draw passed a NaN/inf level at {w}x{h} ({label})"),
                        "Levels are brightness 0..=1; clamp them.",
                    );
                }
            }
        }
        // the real screen. Down from the first page walks colour > space > glue, Up from there
        // goes to glue: the effect's page is reached without knowing the instrument's page count
        let t = track(entry);
        let mut b = Builder::default();
        b.key(50.0, Key::Z, true);
        b.key(80.0, Key::H, true);
        match slot_index(d) {
            0 => b.tap(300.0, Key::Down, 30.0),
            1 => {
                b.tap(300.0, Key::Down, 30.0);
                b.tap(400.0, Key::Down, 30.0);
            }
            _ => b.tap(300.0, Key::Up, 30.0),
        }
        // a strip dragged on the first page (the finger travels, the value follows)
        b.drag(900.0, 300.0, &[(1, 0.1, 0.2)], &[(1, 0.1, 0.9)]);
        b.key(1900.0, Key::H, false);
        b.key(1900.0, Key::Z, false);
        b.evs.sort_by_key(|e| e.t().0);
        let rp = replay::run_track(
            &b.evs,
            &t,
            48_000,
            &Options {
                chunk: 256,
                snap_every: Some(0.1),
            },
        );
        let mut views = t.views();
        let hud = ui::Hud {
            lines: vec!["harness: effect".into()],
        };
        let mut shots: Vec<(&str, oqo_gfx::scene::Scene)> = Vec::new();
        let mut prev = 0.0;
        let mut found = [false; 2];
        for s in &rp.snaps {
            let scene = catch_unwind(AssertUnwindSafe(|| {
                ui::build_views(
                    &s.session,
                    &s.snapshot,
                    &mut views,
                    s.secs,
                    (s.secs - prev) as f32,
                    &hud,
                )
            }));
            prev = s.secs;
            let Ok(scene) = scene else {
                return Check::fail(
                    "view",
                    format!("View::draw panicked in the app at {:.1} s", s.secs),
                    "The view runs on the UI thread: a panic kills the app.",
                );
            };
            for (k, (at, name)) in [(0.8, "fx-page-a"), (1.45, "fx-page-b")].iter().enumerate() {
                if !found[k] && s.secs >= *at - 1e-6 {
                    found[k] = true;
                    shots.push((name, scene_clone(&scene)));
                }
            }
        }
        if shots.len() < 2 {
            return Check::fail(
                "view",
                "the scripted session did not reach both screens",
                "harness bug",
            );
        }
        let (a, bb) = (stage_ink(&shots[0].1), stage_ink(&shots[1].1));
        if a.0 == 0 && bb.0 == 0 {
            return Check::fail(
                "view",
                "the effect's stage is empty",
                "View::draw must draw something: canvas.text(...) / canvas.dot(...). See the template's view.rs.",
            );
        }
        let mut png_note = String::new();
        if let Some(dir) = out_dir {
            // the blank page, for the record
            let empty = {
                let t0 = empty_track(entry);
                let mut b = Builder::default();
                match slot_index(d) {
                    0 => b.tap(100.0, Key::Down, 30.0),
                    1 => {
                        b.tap(100.0, Key::Down, 30.0);
                        b.tap(200.0, Key::Down, 30.0);
                    }
                    _ => b.tap(100.0, Key::Up, 30.0),
                }
                b.tap(500.0, Key::Space, 20.0);
                b.evs.sort_by_key(|e| e.t().0);
                let rp = replay::run_track(
                    &b.evs,
                    &t0,
                    48_000,
                    &Options {
                        chunk: 256,
                        snap_every: Some(0.1),
                    },
                );
                let mut views = t0.views();
                rp.snaps.last().map(|s| {
                    ui::build_views(&s.session, &s.snapshot, &mut views, s.secs, 0.1, &hud)
                })
            };
            if let Some(sc) = empty {
                shots.insert(0, ("fx-empty", sc));
            }
            match headless_device() {
                Some((dev, q, _)) => {
                    let (w, h) = (1280u32, 720u32);
                    let mut r = Renderer::new(dev, q, wgpu::TextureFormat::Rgba8Unorm, w, h);
                    let _ = std::fs::create_dir_all(dir);
                    for (name, sc) in &shots {
                        let p = dir.join(format!("view-{name}.png"));
                        if write_png(&p, w, h, &r.render_to_rgba(sc, 0.5)).is_ok() {
                            files.push(p);
                        }
                    }
                }
                None => png_note = " (no GPU adapter: PNGs skipped)".into(),
            }
        }
        let summary = format!(
            "draws at 7 canvas sizes; stage cells lit with a note held / after a strip drag = {}/{}{png_note}",
            a.0, bb.0
        );
        if a.1 == bb.1 {
            return Check {
                status: Status::Warn,
                fix: "The stage looks identical before and after dragging the first strip: the view ignores the params \
                      (ctx.params) it should show. Draw from ctx.params and ctx.telemetry so it moves with the sound."
                    .into(),
                ..Check::pass("view", summary)
            };
        }
        Check::pass("view", summary)
    });
    (c, files)
}

/// `demo.wav`: a saw playing a short phrase dry; the effect is swapped in live at 2 s (listen
/// for a click: there must be none), then every param is pushed to 0.8 in turn.
pub fn demo_wav(entry: &'static ModuleEntry, dir: &Path) -> std::io::Result<Option<PathBuf>> {
    let d = entry.desc;
    let Ok((mut e, _)) = empty_track(entry).engine(SR) else {
        return Ok(None);
    };
    let n = d.params.len();
    let len = (SR as f64 * (4.5 + 1.5 * n as f64)) as usize;
    let beat = (SR as f64 * 0.5) as u64;
    let degs = [0i16, 2, 4, 2, 0, 4, 5, 2];
    for k in 0..(len as u64 / beat) {
        let id = 10 + k;
        note(&mut e, id, degs[k as usize % degs.len()], k * beat, true);
        note(&mut e, id, 0, k * beat + beat * 2 / 5, false);
    }
    let module = (entry.create)(&InitCtx {
        sample_rate: SR,
        seed: 1,
    });
    let mut norms = [0.0; MAX_SWAP_PARAMS];
    for (i, p) in d.params.iter().enumerate() {
        norms[i] = p.default_norm();
    }
    e.push_command(Command::Swap {
        track: 0,
        slot: fx_slot(d),
        desc: d,
        module,
        params_norm: norms,
        at: Some(2 * SR as u64),
    });
    for i in 0..n {
        e.push_command(Command::SetParam {
            addr: ParamAddr {
                track: 0,
                slot: fx_slot(d),
                param: i as u16,
            },
            norm: 0.8,
            at: Some((SR as f64 * (3.5 + 1.5 * i as f64)) as u64),
        });
    }
    let (mut l, mut r) = (vec![0.0; len], vec![0.0; len]);
    for (a, b) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
        e.process(a, b);
    }
    while e.poll_reply().is_some() {}
    std::fs::create_dir_all(dir)?;
    let p = dir.join("demo.wav");
    analysis::write_wav(&p, &l, &r, SR as u32).map_err(std::io::Error::other)?;
    Ok(Some(p))
}
