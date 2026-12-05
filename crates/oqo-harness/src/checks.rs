//! The checks. Each returns one [`Check`]; thresholds are constants here so a
//! failure message and the number it was compared with always agree.

use crate::alloc;
use crate::dsp;
use crate::rig::{self, Ev, SR, Script};
use crate::{Check, Status};
use oqo_engine::analysis;
use oqo_engine::engine::STEAL_FADE_MS;
use oqo_engine::host_params::{ENV_SUSTAIN, GLIDE, MODE, MODE_LEGATO, MODE_MONO, VOICES};
use oqo_module::*;
use std::path::{Path, PathBuf};
use std::time::Instant;

/// Output level bounds for the reference script at default params (master peak is
/// soft-clipped to 1.0, so "not clipping" means clearly below it).
pub const PEAK_MIN: f32 = 0.02;
pub const PEAK_MAX: f32 = 0.95;
pub const RMS_MAX: f32 = 0.5;
/// A param must move one of the features in [`Feat`] by at least this much.
pub const MIN_RMS_DB: f32 = 1.0;
pub const MIN_CENTROID_RATIO: f32 = 1.08;
pub const MIN_ENV_DB: f32 = 1.5;
pub const MIN_WOBBLE: f32 = 0.02;
pub const MIN_PITCH_RATIO: f32 = 1.006;
pub const MIN_WANDER_CENTS: f32 = 12.0;
pub const MIN_WIDTH: f32 = 0.02;
/// Largest difference between a render and the same render with extra sub-block
/// splits, as a fraction of the render's peak. The host hands voices split-independent
/// env/param values (per-frame envelope, one param line per 64-frame cell), so a
/// module that uses `at(i, n)` is bit-identical (saw, fm: exactly 0). The 1e-4 (-80 dB) limit
/// leaves room for a module's own `Done` cut-off, which is block-granular; one that depends on
/// how its `process` calls are cut differs by percents (see `tests/broken.rs`).
pub const CHUNK_TOL: f32 = 0.0001;
/// Voices still sounding this long after note-off count as hanging.
pub const RELEASE_LIMIT_S: f32 = 2.5;
/// CPU budget: percent of one core at 48 kHz per sounding voice.
pub const CPU_PCT_PER_VOICE: f32 = 3.0;

fn kind_voices(entry: &ModuleEntry) -> usize {
    rig::voices(entry.desc)
}

// ------------------------------------------------------------------ descriptor

pub fn descriptor(entry: &'static ModuleEntry) -> Check {
    let d = entry.desc;
    if let Err(e) = d.validate() {
        return Check::fail(
            "descriptor",
            e,
            "Fix the declaration in desc.rs (ModuleDesc::validate explains the rule that broke).",
        );
    }
    for p in d.params {
        let back = p.to_plain(p.default_norm());
        let tol = 1e-3 * p.default.abs().max(1.0);
        if (back - p.default).abs() > tol {
            return Check::fail(
                "descriptor",
                format!(
                    "param {}: default {} maps to {} and back to {back}",
                    p.id,
                    p.default,
                    p.default_norm()
                ),
                "The range/curve can't represent the default (e.g. Curve::Exp needs min > 0).",
            );
        }
    }
    if let Err(e) = rig::new_engine(entry)
        && matches!(d.kind, Kind::Voiced { .. })
    {
        return Check::fail(
            "descriptor",
            e,
            "create() must return exactly `max_voices` voices (ModuleInstance::Voiced).",
        );
    }
    let mut v = (entry.view)();
    let _ = &mut v;
    let n = d.params.len();
    let summary = match d.kind {
        Kind::Modulator { polarity, .. } => format!(
            "{n} params, {} pages, {} output",
            d.pages.len(),
            if polarity == Polarity::Unipolar {
                "unipolar (0..1)"
            } else {
                "bipolar (-1..1)"
            }
        ),
        _ => format!(
            "{n} params, {} pages, {} voices",
            d.pages.len(),
            kind_voices(entry)
        ),
    };
    if n > 8 {
        return Check {
            status: Status::Warn,
            ..Check::pass("descriptor", summary)
        }
        .with_fix(
            "More than 8 params is a lot to learn; keep the rest for a second module unless each earns its strip.",
        );
    }
    Check::pass("descriptor", summary)
}

impl Check {
    fn with_fix(mut self, f: &str) -> Self {
        self.fix = f.into();
        self
    }
}

// ---------------------------------------------------------------------- output

pub fn output(entry: &'static ModuleEntry) -> Check {
    let d = entry.desc;
    let mut peaks = String::new();
    for (label, norm) in [
        ("defaults", None),
        ("all-min", Some(0.0)),
        ("all-max", Some(1.0)),
    ] {
        let script = rig::standard(d, norm);
        let p = match rig::play(entry, &script, 64) {
            Ok(p) => p,
            Err(e) => return Check::fail("output", e, "The host could not start the module."),
        };
        let st = analysis::stats(&p.l);
        let st_r = analysis::stats(&p.r);
        let bad = st.nan + st_r.nan;
        if bad > 0 {
            let first = p.l.iter().position(|v| !v.is_finite()).unwrap_or(0);
            return Check::fail(
                "output",
                format!(
                    "{bad} NaN/inf samples with params {label} (first at {:.3} s)",
                    first as f32 / SR
                ),
                "Something divides by zero, takes sqrt/ln of a negative or zero, or a filter went \
                 unstable. Clamp inputs (cutoff below Nyquist, resonance below the stability limit) \
                 and test the param extremes.",
            );
        }
        if st.denormal + st_r.denormal > 0 {
            return Check::fail(
                "output",
                format!(
                    "{} denormal samples with params {label}",
                    st.denormal + st_r.denormal
                ),
                "Denormals are slow on some CPUs. Flush tiny values to zero in feedback paths \
                 (filter states, delay lines, envelopes).",
            );
        }
        if norm.is_none() {
            if st.peak < PEAK_MIN {
                return Check::fail(
                    "output",
                    format!(
                        "peak {:.4} < {PEAK_MIN}: nearly silent at default params",
                        st.peak
                    ),
                    "Defaults should sound. Is the voice adding to `out` (out.l[i] += ...), \
                     is its level too low, or does it wait for a param?",
                );
            }
            if st.peak > PEAK_MAX || st.rms > RMS_MAX {
                return Check::fail(
                    "output",
                    format!(
                        "peak {:.3} rms {:.3} (limits {PEAK_MAX} / {RMS_MAX}): driving the master clipper",
                        st.peak, st.rms
                    ),
                    "Lower the voice gain: the host soft-clips the sum at 1.0 and a full chord plus \
                     stolen voices must stay clear of it.",
                );
            }
            peaks = format!("peak {:.3} rms {:.3}", st.peak, st.rms);
        }
    }
    // every choice of every stepped param (a model/mode switch is a different DSP path)
    let choices = rig::stepped_choices(d);
    for c in &choices {
        let p = match rig::play(entry, &rig::choice_script(d, c), 64) {
            Ok(p) => p,
            Err(e) => return Check::fail("output", e, "The host could not start the module."),
        };
        let (st, st_r) = (analysis::stats(&p.l), analysis::stats(&p.r));
        let name = c.name();
        if st.nan + st_r.nan > 0 {
            return Check::fail(
                "output",
                format!("{} NaN/inf samples with {name}", st.nan + st_r.nan),
                "That choice divides by zero, takes sqrt/ln of a negative or zero, or a filter went \
                 unstable. Clamp inputs on every path a stepped param selects.",
            );
        }
        if st.denormal + st_r.denormal > 0 {
            return Check::fail(
                "output",
                format!(
                    "{} denormal samples with {name}",
                    st.denormal + st_r.denormal
                ),
                "Flush tiny values to zero in this choice's feedback paths (filter states, delay lines).",
            );
        }
        if st.peak.max(st_r.peak) > PEAK_MAX || st.rms.max(st_r.rms) > RMS_MAX {
            return Check::fail(
                "output",
                format!(
                    "{name}: peak {:.3} rms {:.3} (limits {PEAK_MAX} / {RMS_MAX}): driving the master clipper",
                    st.peak.max(st_r.peak),
                    st.rms.max(st_r.rms)
                ),
                "Level-match the choices (a per-choice gain table next to the labels): a chord and \
                 stolen voices must stay clear of the master soft clip whatever is selected.",
            );
        }
        if st.peak < PEAK_MIN {
            return Check::fail(
                "output",
                format!("{name}: peak {:.4} < {PEAK_MIN}: nearly silent", st.peak),
                "Every choice should sound at default params (or drop the choice).",
            );
        }
    }
    let swept = if choices.is_empty() {
        String::new()
    } else {
        format!("; {} stepped choices each clean and audible", choices.len())
    };
    Check::pass(
        "output",
        format!("{peaks}; clean at default/min/max params{swept}"),
    )
}

// ---------------------------------------------------------------------- params

#[derive(Clone, Copy, Debug)]
struct Feat {
    rms_db: f32,
    centroid: f32,
    early_centroid: f32,
    env_db: f32,
    wobble: f32,
    pitch: f32,
    wander: f32,
    width: f32,
}

fn measure(l: &[f32], r: &[f32], onset: usize) -> Feat {
    let s = |a: f32, b: f32| (onset + (a * SR) as usize, onset + (b * SR) as usize);
    let seg = |x: &[f32], a: f32, b: f32| {
        let (a, b) = s(a, b);
        x[a.min(x.len())..b.min(x.len())].to_vec()
    };
    let steady = seg(l, 0.1, 0.55);
    let early = seg(l, 0.0, 0.05);
    let sr = SR;
    let mid: Vec<f32> = l.iter().zip(r).map(|(a, b)| a - b).collect();
    let sum: Vec<f32> = l.iter().zip(r).map(|(a, b)| a + b).collect();
    Feat {
        rms_db: dsp::db(dsp::rms(&steady)),
        centroid: dsp::centroid_hz(&steady, sr),
        early_centroid: dsp::centroid_hz(&early, sr),
        env_db: dsp::db(dsp::rms(&seg(l, 0.0, 0.06))) - dsp::db(dsp::rms(&seg(l, 0.3, 0.5))),
        wobble: dsp::wobble(&steady, sr),
        pitch: dsp::pitch_hz(&steady[..steady.len().min(4096)], sr),
        wander: dsp::wander_cents(&steady, sr),
        width: dsp::rms(&seg(&mid, 0.1, 0.55)) / (dsp::rms(&seg(&sum, 0.1, 0.55)) + 1e-6),
    }
}

/// Names of the features that differ by more than their threshold across `fs`.
fn moved(fs: &[Feat]) -> Vec<String> {
    let spread = |f: fn(&Feat) -> f32| {
        let v: Vec<f32> = fs.iter().map(f).collect();
        let (mn, mx) = (
            v.iter().cloned().fold(f32::MAX, f32::min),
            v.iter().cloned().fold(f32::MIN, f32::max),
        );
        (mn, mx)
    };
    let ratio = |f: fn(&Feat) -> f32| {
        let (mn, mx) = spread(f);
        if mn <= 1.0 {
            if mx > 1.0 { f32::MAX } else { 1.0 }
        } else {
            mx / mn
        }
    };
    let diff = |f: fn(&Feat) -> f32| {
        let (mn, mx) = spread(f);
        mx - mn
    };
    let mut out = Vec::new();
    let mut add = |name: &str, v: f32, unit: &str| out.push(format!("{name} {v:.2}{unit}"));
    let v = diff(|f| f.rms_db);
    if v >= MIN_RMS_DB {
        add("level", v, " dB");
    }
    let v = ratio(|f| f.centroid);
    if v >= MIN_CENTROID_RATIO {
        add("brightness", v.min(99.0), "x");
    }
    let v = ratio(|f| f.early_centroid);
    if v >= MIN_CENTROID_RATIO {
        add("attack brightness", v.min(99.0), "x");
    }
    let v = diff(|f| f.env_db);
    if v >= MIN_ENV_DB {
        add("envelope", v, " dB");
    }
    let v = diff(|f| f.wobble);
    if v >= MIN_WOBBLE {
        add("beating", v, "");
    }
    let v = ratio(|f| f.pitch);
    if v >= MIN_PITCH_RATIO {
        add("pitch", v.min(99.0), "x");
    }
    let v = diff(|f| f.wander);
    if v >= MIN_WANDER_CENTS {
        add("pitch wander", v, " c");
    }
    let v = diff(|f| f.width);
    if v >= MIN_WIDTH {
        add("stereo width", v, "");
    }
    out
}

pub(crate) fn sweep_points(p: &ParamDesc) -> Vec<f32> {
    match p.kind {
        ParamKind::Stepped { labels } => {
            let n = labels.len();
            (0..n).map(|i| i as f32 / (n - 1) as f32).collect()
        }
        ParamKind::Cyclic { .. } => vec![0.0, 0.25, 0.5, 0.75],
        _ => vec![0.0, 0.25, 0.5, 0.75, 1.0],
    }
}

pub fn params(entry: &'static ModuleEntry) -> Check {
    let d = entry.desc;
    let onset = (0.1 * SR) as usize;
    let mut lines = Vec::new();
    for (i, p) in d.params.iter().enumerate() {
        let mut best: Vec<String> = Vec::new();
        for degree in [3i16, 12] {
            let mut fs = Vec::new();
            for norm in sweep_points(p) {
                let s = Script::new(0.1 + 0.7)
                    .at_frame(0, Ev::Param(i, norm))
                    .at(0.1, Ev::On(1, degree));
                let played = match rig::play(entry, &s, 64) {
                    Ok(p) => p,
                    Err(e) => {
                        return Check::fail("params", e, "The host could not start the module.");
                    }
                };
                if played.l.iter().any(|v| !v.is_finite()) {
                    return Check::fail(
                        "params",
                        format!("NaN/inf while sweeping {} to {norm:.2}", p.name),
                        "Clamp this param's effect inside the DSP.",
                    );
                }
                fs.push(measure(&played.l, &played.r, onset));
            }
            let m = moved(&fs);
            if m.len() > best.len() {
                best = m;
            }
        }
        if best.is_empty() {
            return Check::fail(
                "params",
                format!(
                    "param {} ({}, index {i}) changed nothing audible when swept across its range",
                    p.id, p.name
                ),
                format!(
                    "Looked for: level >= {MIN_RMS_DB} dB, brightness >= {:.0}%, attack brightness, \
                     envelope shape >= {MIN_ENV_DB} dB, beating, pitch >= {:.1}%, pitch wander >= \
                     {MIN_WANDER_CENTS} cents or stereo width, on two notes. Check that the voice \
                     reads `ctx.params.get({i})` in process() (not only in start()), that it \
                     reaches the DSP, and that the range is wide enough to hear. If the effect is \
                     real but only audible in a context the harness does not play, widen the range \
                     or tell the lead.",
                    (MIN_CENTROID_RATIO - 1.0) * 100.0,
                    (MIN_PITCH_RATIO - 1.0) * 100.0
                ),
            );
        }
        lines.push(format!("{}: {}", p.name, best.join(", ")));
    }
    Check::pass("params", lines.join(" | "))
}

// -------------------------------------------------------------------- realtime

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
    let mut total = (0usize, 0usize);
    let mut scripts: Vec<(String, Script)> = [
        ("defaults", None),
        ("all params 0", Some(0.0)),
        ("all params 1", Some(1.0)),
    ]
    .into_iter()
    .map(|(name, norm)| (name.to_string(), rig::standard(d, norm)))
    .collect();
    let choices = rig::stepped_choices(d);
    scripts.extend(
        choices
            .iter()
            .map(|c| (format!("stepped {}", c.name()), rig::choice_script(d, c))),
    );
    let mut culprits: Vec<String> = Vec::new();
    for (name, script) in scripts {
        let (mut engine, _shared) = match rig::new_engine(entry) {
            Ok(e) => e,
            Err(e) => return Check::fail("realtime", e, "The host could not start the module."),
        };
        // commands, then the whole script in 64-frame callbacks, all guarded
        let ((), n, bytes) = alloc::count(|| {
            rig::queue(&mut engine, &script);
            let (mut l, mut r) = ([0.0f32; 64], [0.0f32; 64]);
            for _ in 0..script.len / 64 {
                engine.process(&mut l, &mut r);
            }
        });
        if n > 0 {
            culprits.push(name);
        }
        total.0 += n;
        total.1 += bytes;
    }
    if total.0 > 0 {
        return Check::fail(
            "realtime",
            format!(
                "{} allocations/frees ({} bytes) inside process/start/reset (in: {})",
                total.0,
                total.1,
                culprits.join(", ")
            ),
            "The audio thread must not allocate or free. Typical culprits: Vec::new/push/resize, \
             Box::new, String/format!, .clone() or .collect() of a Vec, dropping a Vec. Allocate \
             everything in create() (or Voice::new) and reuse it.",
        );
    }
    Check::pass(
        "realtime",
        format!(
            "no allocation or free in process/start/reset (3 scripts + {} stepped choices, 64-frame callbacks)",
            choices.len()
        ),
    )
}

// ---------------------------------------------------------------------- chunks

fn chunk_script(d: &ModuleDesc) -> Script {
    let mut s = Script::new(1.0)
        .at_frame(53, Ev::On(1, 3))
        .at_frame(20_011, Ev::Off(1))
        .at_frame(24_000, Ev::On(2, 0))
        .at_frame(24_000, Ev::On(3, 4))
        .at_frame(24_000, Ev::On(4, 7))
        .at_frame(40_003, Ev::Off(2))
        .at_frame(40_003, Ev::Off(3))
        .at_frame(40_003, Ev::Off(4));
    let _ = d;
    s.len = 48_000;
    s
}

/// Describes the script event nearest `frame` (the last one at or before it,
/// else the next) and a hint matched to what that suggests.
fn nearest_event(script: &Script, frame: u64) -> (String, &'static str) {
    let named = |e: Ev| match e {
        Ev::On(id, deg) => Some(format!("note-on id {id} (scale degree {deg})")),
        Ev::Off(id) => Some(format!("note-off id {id}")),
        Ev::Param(i, _) => Some(format!("param {i} change")),
        Ev::Host(i, _) => Some(format!("host param {i} change")),
        Ev::Split => None,
    };
    let mut before: Option<(u64, String)> = None;
    let mut after: Option<(u64, String)> = None;
    for &(t, e) in &script.evs {
        let Some(name) = named(e) else { continue };
        if t <= frame && before.as_ref().is_none_or(|b| t >= b.0) {
            before = Some((t, name));
        } else if t > frame && after.as_ref().is_none_or(|a| t < a.0) {
            after = Some((t, name));
        }
    }
    match (before, after) {
        (Some((t, name)), _) => {
            let late = frame - t;
            (
                format!(
                    "nearest event: {name} at frame {t} ({:.3} s), {late} frames earlier (the voice playing that note)",
                    t as f32 / SR
                ),
                if late < 256 {
                    "The divergence starts right at a note start: check start() and the first process() calls (state that start() sets from ctx values that differ per split)."
                } else {
                    "The divergence is well after the last event, so it is not about note starts."
                },
            )
        }
        (None, Some((t, name))) => (
            format!(
                "nearest event: {name} at frame {t}, {} frames later",
                t - frame
            ),
            "The divergence is before the first note.",
        ),
        (None, None) => ("no events in the script".into(), ""),
    }
}

pub fn chunks(entry: &'static ModuleEntry) -> Check {
    let base_script = chunk_script(entry.desc);
    let base = match rig::play(entry, &base_script, 64) {
        Ok(p) => p,
        Err(e) => return Check::fail("chunks", e, "The host could not start the module."),
    };
    let base_peak = analysis::stats(&base.l).peak;
    let mut worst = (0.0f32, "");
    for (label, splits) in [
        (
            "every 61 frames",
            (61..48_000u64).step_by(61).collect::<Vec<_>>(),
        ),
        (
            "every frame around the notes, then every 211",
            (0..300u64)
                .chain(23_900..24_100)
                .chain((24_100..48_000).step_by(211))
                .collect(),
        ),
        ("at 1, 2, 3, 5, 8, 13, ... (fibonacci)", {
            let (mut a, mut b) = (1u64, 2u64);
            let mut v = Vec::new();
            while a < 48_000 {
                v.push(a);
                (a, b) = (b, a + b);
            }
            v
        }),
    ] {
        let mut s = base_script.clone();
        for t in splits {
            s = s.at_frame(t, Ev::Split);
        }
        let p = match rig::play(entry, &s, 64) {
            Ok(p) => p,
            Err(e) => return Check::fail("chunks", e, "The host could not start the module."),
        };
        let diff = base
            .l
            .iter()
            .zip(&p.l)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0f32, f32::max);
        let diff = diff / base_peak.max(0.1);
        if diff > CHUNK_TOL || diff.is_nan() {
            let at = base
                .l
                .iter()
                .zip(&p.l)
                .position(|(a, b)| {
                    (a - b).abs() > CHUNK_TOL * base_peak.max(0.1) || a.is_nan() != b.is_nan()
                })
                .unwrap_or(0);
            let (near, hint) = nearest_event(&base_script, at as u64);
            return Check::fail(
                "chunks",
                format!(
                    "output changes by {:.4}% of peak (limit {:.4}%) when the host splits sub-blocks {label}; first divergence at {:.3} s (frame {at}), {near}",
                    diff * 100.0,
                    CHUNK_TOL * 100.0,
                    at as f32 / SR
                ),
                format!(
                    "process() is called with any 1..=64 frames and the output must not depend on \
                     where those splits fall. {hint} Usual causes: per-call counters (advance by \
                     `ctx.frames`, not 1 per call); block-rate state that assumes frames == 64; a \
                     `for i in 0..64` loop that ignores ctx.frames; reading `.to`/`.from` of a \
                     ramp, pitch or env once per call for something audible (use `.at(i, n)` per \
                     frame: host env, param ramps and pitch are split-independent only that way)."
                ),
            );
        }
        if diff > worst.0 {
            worst = (diff, label);
        }
    }
    Check::pass(
        "chunks",
        format!(
            "3 split patterns, worst difference {:.5}% of peak (limit {:.4}%)",
            worst.0 * 100.0,
            CHUNK_TOL * 100.0
        ),
    )
}

// --------------------------------------------------------------------- release

pub fn release(entry: &'static ModuleEntry) -> Check {
    let (mut engine, _s) = match rig::new_engine(entry) {
        Ok(e) => e,
        Err(e) => return Check::fail("release", e, "The host could not start the module."),
    };
    let n = kind_voices(entry).min(4);
    let off_at = (0.3 * SR) as usize;
    for k in 0..n {
        engine.push_command(rig::command(Ev::On(1 + k as u64, 3 + 2 * k as i16), 0));
        engine.push_command(rig::command(Ev::Off(1 + k as u64), off_at as u64));
    }
    let _ = rig::render(&mut engine, off_at, 64);
    if engine.active_voices() == 0 {
        return Check::fail(
            "release",
            "no voice was active while the note was held",
            "Under EnvPolicy::Host a voice stays active until the host envelope ends; under Own it must not return Done while sounding.",
        );
    }
    let mut waited = 0.0f32;
    while engine.active_voices() > 0 && waited < RELEASE_LIMIT_S {
        let _ = rig::render(&mut engine, 4800, 64);
        waited += 0.1;
    }
    if engine.active_voices() > 0 {
        return Check::fail(
            "release",
            format!(
                "{} voice(s) still active {RELEASE_LIMIT_S} s after note-off (hanging note)",
                engine.active_voices()
            ),
            "A voice must end after its release: under EnvPolicy::Own return VoiceStatus::Done \
             once it is silent (e.g. when your own envelope is below -80 dB after gate == false); \
             under Host the host frees it, so check you do not clamp ctx.env or restart yourself.",
        );
    }
    let (l, _) = rig::render(&mut engine, 24_000, 64);
    let tail = dsp::rms(&l);
    if tail > 1e-4 {
        return Check::fail(
            "release",
            format!(
                "voices were freed but output is still {:.1} dBFS afterwards",
                dsp::db(tail)
            ),
            "Something outside the voices (a static, a shared buffer) keeps sounding; voices must write only into `out` and keep no state after reset().",
        );
    }
    Check::pass(
        "release",
        format!("{n} voices freed {waited:.1} s after note-off, silent afterwards"),
    )
}

// ----------------------------------------------------------------- voice modes

/// Inside a click window a render may not jump from one sample to the next by
/// more than this many times the largest jump of the settled sound just before
/// it. A hard restart of a sounding voice is a step of about its amplitude: 5-50x.
pub const CLICK_RATIO: f32 = 2.0;
/// ... and a jump below this (about -54 dBFS) is never a click.
pub const CLICK_FLOOR: f32 = 0.002;

/// Largest sample-to-sample difference.
pub fn max_jump(x: &[f32]) -> f32 {
    x.windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max)
}

/// One voice-mode scenario: host settings, notes, and where to look for clicks.
pub struct Scenario {
    pub name: &'static str,
    pub script: Script,
    /// `(start s, length s)`: moments where the host moves a sounding voice
    /// (steal, retrigger, legato continuation, glide), each preceded by >= 1.2 s
    /// of settled sound that serves as the reference.
    pub windows: Vec<(f32, f32)>,
}

const FADE_S: f32 = STEAL_FADE_MS * 0.001;

/// Notes spaced 1.3 s apart so every sound has settled before the next event.
/// The last note-off is at 6.9 s; the script ends 2.6 s later.
fn scenario(
    name: &'static str,
    setup: &[Ev],
    notes: &[(f32, Ev)],
    windows: &[f32],
    win_len: f32,
) -> Scenario {
    let mut s = Script::new(9.5).at_frame(0, Ev::Host(ENV_SUSTAIN, 0.8));
    for &e in setup {
        s = s.at_frame(0, e);
    }
    for &(t, e) in notes {
        s = s.at(t, e);
    }
    Scenario {
        name,
        script: s,
        windows: windows.iter().map(|&t| (t, win_len)).collect(),
    }
}

/// A line of notes that overlap, return to held ones and end in silence.
fn line() -> Vec<(f32, Ev)> {
    vec![
        (0.1, Ev::On(1, 0)),
        (1.4, Ev::On(2, 2)),
        (2.7, Ev::On(3, 4)),
        (4.0, Ev::Off(3)),
        (5.3, Ev::Off(2)),
        (6.9, Ev::Off(1)),
    ]
}

pub fn scenarios(d: &ModuleDesc) -> Vec<Scenario> {
    let mono = Ev::Host(MODE, MODE_MONO as f32);
    let legato = Ev::Host(MODE, MODE_LEGATO as f32);
    let ev = [1.4, 2.7, 4.0, 5.3];
    let glide = |s: f32| Ev::Host(GLIDE, s);
    let mut v = vec![
        // free voices only: nothing is moved, the checks are no NaN / no hang / split independence
        scenario("poly", &[], &line(), &[], 0.0),
        scenario("poly+glide", &[glide(0.12)], &line(), &[], 0.0),
        scenario("mono", &[mono], &line(), &ev, FADE_S + 0.001),
        scenario("legato", &[legato], &line(), &ev, 0.005),
        scenario(
            "mono+glide",
            &[mono, glide(0.2)],
            &line(),
            &ev,
            FADE_S + 0.001,
        ),
        scenario("legato+glide", &[legato, glide(0.2)], &line(), &ev, 0.005),
    ];
    if matches!(d.kind, Kind::Voiced { spec, .. } if spec.max_voices > 2) {
        // two voices, ten notes 0.6 s apart: the 3rd on steal a sounding voice, each at
        // a different phase of the old one (a restart can hide at a zero crossing)
        let degrees = [0i16, 2, 4, 7, 5, 3, 6, 1, 8, 4];
        let mut notes = Vec::new();
        let mut windows = Vec::new();
        for (k, &deg) in degrees.iter().enumerate() {
            let t = 0.1 + 0.6 * k as f32 + 0.0037 * (k * k) as f32; // uneven: other phases
            notes.push((t, Ev::On(1 + k as u64, deg)));
            notes.push((6.2 + 0.01 * k as f32, Ev::Off(1 + k as u64)));
            if k >= 2 {
                windows.push(t);
            }
        }
        v.push(scenario(
            "2 voices",
            &[Ev::Host(VOICES, 1.0)], // choice index 1 = 2 voices
            &notes,
            &windows,
            FADE_S + 0.001,
        ));
    }
    v
}

/// Largest click ratio over a scenario's windows: (jump, reference) of the worst.
pub fn click_of(l: &[f32], windows: &[(f32, f32)]) -> (f32, f32, f32) {
    let at = |t: f32| (t * SR) as usize;
    let mut worst = (0.0f32, 0.0f32, 0.0f32); // ratio, jump, at
    for &(t, len) in windows {
        let reference = max_jump(&l[at(t - 0.06)..at(t - 0.01)]).max(1e-5);
        // from one sample before: a step lands on the difference into the first sample
        let jump = max_jump(&l[at(t) - 1..(at(t + len)).min(l.len())]);
        if jump / reference > worst.0 && jump > CLICK_FLOOR {
            worst = (jump / reference, jump, t);
        }
    }
    worst
}

fn script_with_splits(base: &Script, splits: impl IntoIterator<Item = u64>) -> Script {
    let mut s = base.clone();
    for t in splits {
        s = s.at_frame(t, Ev::Split);
    }
    s
}

/// Plays `script` on a fresh host whose steal fade is `fade_ms` (None = default).
fn play_fade(
    entry: &'static ModuleEntry,
    script: &Script,
    fade_ms: Option<f32>,
) -> Result<rig::Played, String> {
    let (mut engine, shared) = rig::new_engine(entry)?;
    if let Some(ms) = fade_ms {
        engine.set_steal_fade_ms(ms);
    }
    rig::queue(&mut engine, script);
    let (l, r) = rig::render(&mut engine, script.len, 64);
    Ok(rig::Played {
        l,
        r,
        engine,
        shared,
    })
}

/// The "2 voices" scenario with the host's steal fade overridden (tests only):
/// `(click ratio, jump)` of the worst steal.
pub fn steal_click(
    entry: &'static ModuleEntry,
    fade_ms: Option<f32>,
) -> Result<(f32, f32), String> {
    let sc = scenarios(entry.desc)
        .into_iter()
        .find(|s| s.name == "2 voices")
        .ok_or("module has too few voices for the steal scenario")?;
    let p = play_fade(entry, &sc.script, fade_ms)?;
    let (ratio, jump, _) = click_of(&p.l, &sc.windows);
    Ok((ratio, jump))
}

pub fn modes(entry: &'static ModuleEntry) -> Check {
    let mut worst_ratio = (0.0f32, "");
    let mut worst_chunk = 0.0f32;
    let list = scenarios(entry.desc);
    for sc in &list {
        let (name, script) = (sc.name, &sc.script);
        let p = match play_fade(entry, script, None) {
            Ok(p) => p,
            Err(e) => return Check::fail("modes", e, "The host could not start the module."),
        };
        if let Some(i) = p.l.iter().position(|v| !v.is_finite()) {
            return Check::fail(
                "modes",
                format!("NaN/inf in voice mode '{name}' at {:.3} s", i as f32 / SR),
                "A voice produced a non-finite sample after a mode-specific event (legato \
                 continuation, glide pitch ramp, a steal restart). Pitch can now ramp within a call: \
                 do not divide by (pitch.to - pitch.from), and recompute phase increments from \
                 `ctx.pitch.at(i, n)`.",
            );
        }
        if p.engine.active_voices() > 0 {
            return Check::fail(
                "modes",
                format!(
                    "{} voice(s) still active 2.6 s after the last note-off in voice mode '{name}' (hanging note)",
                    p.engine.active_voices(),
                ),
                "A voice must end after its release in every voice mode. Under EnvPolicy::Own \
                 return VoiceStatus::Done once silent; the host does not retrigger or hold voices \
                 for you.",
            );
        }
        let (ratio, jump, t) = click_of(&p.l, &sc.windows);
        if ratio > CLICK_RATIO {
            let (near, _) = nearest_event(script, (t * SR) as u64);
            return Check::fail(
                "modes",
                format!(
                    "click in voice mode '{name}' at {t:.3} s: a sample-to-sample jump of {jump:.4} is {ratio:.1}x the settled sound's {:.4} (limit {CLICK_RATIO}x); {near}",
                    jump / ratio
                ),
                "Something moved discontinuously: a voice restarted while audible (the host fades \
                 stolen voices out over 3 ms and only then calls start(), so start() may reset \
                 anything), or the module jumps its pitch/phase when ctx.pitch changes (legato \
                 and glide move the pitch and never call start()): use `ctx.pitch.at(i, n)` per \
                 frame and keep phases continuous.",
            );
        }
        if ratio > worst_ratio.0 {
            worst_ratio = (ratio, name);
        }
        // chunk independence in this mode: split every 61 frames, and densely around notes
        let peak = analysis::stats(&p.l).peak.max(0.1);
        let events: Vec<u64> = script
            .evs
            .iter()
            .filter(|e| matches!(e.1, Ev::On(..) | Ev::Off(..)))
            .map(|e| e.0)
            .collect();
        let dense: Vec<u64> = events
            .iter()
            .flat_map(|&t| t.saturating_sub(40)..t + 400)
            .collect();
        for (label, splits) in [
            (
                "every 61 frames",
                (61..script.len as u64).step_by(61).collect::<Vec<_>>(),
            ),
            ("densely around every note", dense),
        ] {
            let q = match play_fade(entry, &script_with_splits(script, splits), None) {
                Ok(q) => q,
                Err(e) => return Check::fail("modes", e, "The host could not start the module."),
            };
            let diff =
                p.l.iter()
                    .zip(&q.l)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0f32, f32::max)
                    / peak;
            if diff > CHUNK_TOL || diff.is_nan() {
                let at =
                    p.l.iter()
                        .zip(&q.l)
                        .position(|(a, b)| (a - b).abs() > CHUNK_TOL * peak)
                        .unwrap_or(0);
                let (near, _) = nearest_event(script, at as u64);
                return Check::fail(
                    "modes",
                    format!(
                        "in voice mode '{name}' the output changes by {:.4}% of peak (limit {:.4}%) when the host splits sub-blocks {label}; first divergence at {:.3} s; {near}",
                        diff * 100.0,
                        CHUNK_TOL * 100.0,
                        at as f32 / SR
                    ),
                    "Glide makes ctx.pitch a ramp (linear in semitones) over each sub-block: derive \
                     the frequency per frame from `ctx.pitch.at(i, n)`, never from `.from`/`.to` once \
                     per call or a Hz-linear interpolation between them.",
                );
            }
            worst_chunk = worst_chunk.max(diff);
        }
    }
    Check::pass(
        "modes",
        format!(
            "{} voice modes (poly, mono, legato, glide, voice limit): no NaN, no hanging voice, \
             worst click {:.2}x settled steepness ('{}', limit {CLICK_RATIO}x), split difference {:.5}% of peak",
            list.len(),
            worst_ratio.0,
            worst_ratio.1,
            worst_chunk * 100.0
        ),
    )
}

// ------------------------------------------------------------------------- cpu

pub fn cpu(entry: &'static ModuleEntry) -> Check {
    let d = entry.desc;
    let v = kind_voices(entry);
    let mut s = Script::new(2.0);
    for k in 0..v as u64 {
        s = s.at_frame(0, Ev::On(1 + k, (k as i16) * 2 + 1));
    }
    // best of `reps` renders of `script`, as percent of a core per voice
    let measure = |script: &Script, reps: usize| -> Result<f64, String> {
        let mut best = f64::MAX;
        for _ in 0..reps {
            let (mut engine, _sh) = rig::new_engine(entry)?;
            rig::queue(&mut engine, script);
            let (mut l, mut r) = ([0.0f32; 64], [0.0f32; 64]);
            let t = Instant::now();
            for _ in 0..script.len / 64 {
                engine.process(&mut l, &mut r);
            }
            best = best.min(t.elapsed().as_secs_f64());
        }
        Ok(best / (script.len as f64 / SR as f64) * 100.0 / v as f64)
    };
    let mut pct = match measure(&s, 3) {
        Ok(p) => p,
        Err(e) => return Check::fail("cpu", e, "The host could not start the module."),
    };
    // the same, with every voice held on each choice of each stepped param: the dearest
    // choice (a model, a mode) is the one that sets the budget
    let mut worst = String::new();
    for c in rig::stepped_choices(d) {
        let mut cs = Script::new(1.0).at_frame(
            0,
            Ev::Param(c.param, d.params[c.param].to_norm(c.index as f32)),
        );
        for k in 0..v as u64 {
            cs = cs.at_frame(0, Ev::On(1 + k, (k as i16) * 2 + 1));
        }
        match measure(&cs, 2) {
            Ok(p) if p > pct => {
                pct = p;
                worst = format!(" (worst: {})", c.name());
            }
            Ok(_) => {}
            Err(e) => return Check::fail("cpu", e, "The host could not start the module."),
        }
    }
    let summary = format!(
        "{pct:.2}% of a core per voice at 48 kHz{worst} ({v} voices: {:.1}%), budget {CPU_PCT_PER_VOICE}%",
        pct * v as f64
    );
    if pct as f32 > CPU_PCT_PER_VOICE {
        return Check::fail(
            "cpu",
            summary,
            "Too expensive per voice. Move work out of the per-sample loop (refresh filter \
             coefficients every N samples, no powf/exp/sin per sample), avoid per-sample branches \
             on params, or lower max_voices. (Run in release for a true number: `just module <id>`.)",
        );
    }
    Check::pass("cpu", summary)
}

// ------------------------------------------------------------------- demo wav

/// A short phrase plus a tour through every param, to listen to.
pub fn demo_wav(entry: &'static ModuleEntry, dir: &Path) -> std::io::Result<Option<PathBuf>> {
    let d = entry.desc;
    let mut s = Script::new(0.0);
    let mut t = 0.0f32;
    for (k, deg) in [0i16, 2, 4, 7, 4, 2].into_iter().enumerate() {
        s = s
            .at(t, Ev::On(100 + k as u64, deg))
            .at(t + 0.28, Ev::Off(100 + k as u64));
        t += 0.3;
    }
    t += 0.2;
    for (k, deg) in [0i16, 2, 4].into_iter().enumerate() {
        s = s
            .at(t, Ev::On(200 + k as u64, deg))
            .at(t + 1.0, Ev::Off(200 + k as u64));
    }
    t += 1.6;
    for (i, p) in d.params.iter().enumerate() {
        let _ = p;
        s = s
            .at(t, Ev::On(300 + i as u64, 3))
            .at(t + 1.3, Ev::Off(300 + i as u64));
        for step in 0..=10 {
            s = s.at(t + 0.12 * step as f32, Ev::Param(i, step as f32 / 10.0));
        }
        s = s.at(t + 1.4, Ev::Param(i, p.default_norm()));
        t += 1.7;
    }
    s.len = ((t + 0.5) * SR) as usize;
    let Ok(p) = rig::play(entry, &s, 256) else {
        return Ok(None);
    };
    std::fs::create_dir_all(dir)?;
    let path = dir.join("demo.wav");
    analysis::write_wav(&path, &p.l, &p.r, SR as u32)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(Some(path))
}

/// The voice modes in a row (poly, mono, legato, mono+glide, legato+glide), 8 s each,
/// to listen to: the same notes in every mode.
pub fn modes_wav(entry: &'static ModuleEntry, dir: &Path) -> std::io::Result<Option<PathBuf>> {
    let (mut l, mut r) = (Vec::new(), Vec::new());
    for sc in scenarios(entry.desc) {
        if !["poly", "mono", "legato", "mono+glide", "legato+glide"].contains(&sc.name) {
            continue;
        }
        let Ok(p) = rig::play(entry, &sc.script, 256) else {
            return Ok(None);
        };
        let n = (8.0 * SR) as usize;
        l.extend_from_slice(&p.l[..n.min(p.l.len())]);
        r.extend_from_slice(&p.r[..n.min(p.r.len())]);
    }
    std::fs::create_dir_all(dir)?;
    let path = dir.join("modes.wav");
    analysis::write_wav(&path, &l, &r, SR as u32)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(Some(path))
}
