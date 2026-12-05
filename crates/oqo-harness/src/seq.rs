//! Checks for sequencer modules. A sequencer is run inside the real host
//! (`oqo_engine::Engine`, slot 0 or 1 in front of an instrument) with scripted
//! keys, clicks and tempo changes; the notes that reach the instrument are read
//! from the engine's tap, so what is checked is exactly what the app plays.
//!
//! Most checks use a silent stand-in instrument (fast); `chunks`, `realtime`,
//! `cpu` and the demo use the real saw so the audio path is covered too.

use crate::alloc;
use crate::rig::SR;
use crate::view::{Rec, stage_signature};
use crate::{Check, Status, guarded};
use oqo::session::Session;
use oqo::ui::{self, Hud, Views};
use oqo_engine::analysis;
use oqo_engine::host_params::{HOST_PARAMS, TEMPO};
use oqo_engine::{Engine, Shared};
use oqo_gfx::{Renderer, headless_device, write_png};
use oqo_module::*;
use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;

/// An On this soon after a key-down counts as "caused by the key" (a strum rolls a chord over ≤ 120 ms).
pub const KEY_WINDOW_S: f32 = 0.15;
/// Subdivisions of a beat a clock-driven On may sit on: quarters, eighths and their
/// triplets, sixteenths and triplets, 32nds, 64ths.
pub const GRIDS: [f64; 8] = [1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0, 16.0];
/// Largest distance from a grid point, in samples (steps fire on the first sample at or
/// after the grid point, so one sample is normal; the rest is the clock's own rounding).
pub const GRID_TOL_SAMPLES: f64 = 1.5;
/// Notes may not still be starting this long after the last key and click.
pub const TAIL_S: f32 = 2.0;
/// Sequencer CPU budget: percent of one core at 48 kHz on top of the instrument.
pub const CPU_PCT: f64 = 1.0;
const TAP_CAP: usize = 1 << 15;

// ------------------------------------------------------------------ stand-in instrument

static NO_PAGES: [PageDesc; 0] = [];
static NULL_DESC: ModuleDesc = ModuleDesc {
    about: "",
    id: "harness-null",
    name: "NULL",
    kind: Kind::Voiced {
        spec: VoiceSpec {
            max_voices: 8,
            default_voices: 8,
            env: EnvPolicy::Host,
        },
        keys: KeyLayout::Isomorphic,
    },
    params: &[],
    pages: &NO_PAGES,
    action: None,
    presets: &[],
    telemetry: &[],
};
struct NullVoice;
impl Voice for NullVoice {
    fn start(&mut self, _: &VoiceStart, _: &VoiceCtx) {}
    fn process(&mut self, _: &VoiceCtx, _: &mut Stereo, _: &mut Telemetry) -> VoiceStatus {
        VoiceStatus::Active
    }
    fn reset(&mut self) {}
}
struct NullView;
impl View for NullView {
    fn draw(&mut self, _: &ViewCtx, _: &mut dyn Canvas) {}
}
static NULL: ModuleEntry = ModuleEntry {
    desc: &NULL_DESC,
    create: |_| {
        ModuleInstance::Voiced(
            (0..8)
                .map(|_| Box::new(NullVoice) as Box<dyn Voice>)
                .collect(),
        )
    },
    view: || Box::new(NullView),
};

fn saw() -> &'static ModuleEntry {
    oqo_modules::find("saw").expect("the saw is registered")
}

// ------------------------------------------------------------------ scripts

#[derive(Clone, Copy, Debug)]
pub struct Key {
    pub on: f32,
    pub off: f32,
    pub degree: i16,
    pub mods: u8,
}

/// Keys, clicks (the module's action, press+release) and tempo changes, in seconds.
#[derive(Clone, Debug, Default)]
pub struct Script {
    pub keys: Vec<Key>,
    pub clicks: Vec<f32>,
    pub tempo: Vec<(f32, f32)>,
    pub secs: f32,
}

fn key(on: f32, off: f32, degree: i16) -> Key {
    Key {
        on,
        off,
        degree,
        mods: 0,
    }
}

/// The reference scenarios: a held key, a chord, rapid taps, modifiers, the
/// action clicked on and off, and a tempo that changes while a key is held.
pub fn scenarios() -> Vec<(&'static str, Script)> {
    let mut mods = vec![
        key(0.3, 1.0, 0),
        key(1.2, 1.9, 2),
        key(2.1, 2.8, 4),
        key(3.0, 3.7, 1),
    ];
    mods[1].mods = Mods::CTRL;
    mods[2].mods = Mods::OPT;
    mods[3].mods = Mods::CTRL | Mods::OPT;
    vec![
        (
            "single",
            Script {
                keys: vec![key(0.3, 1.3, 0)],
                secs: 6.0,
                ..Default::default()
            },
        ),
        (
            "chord",
            Script {
                keys: vec![key(0.3, 1.8, 0), key(0.31, 1.9, 2), key(0.32, 2.0, 4)],
                secs: 6.0,
                ..Default::default()
            },
        ),
        (
            "taps",
            Script {
                keys: (0..8)
                    .map(|k| key(0.5 + 0.3 * k as f32, 0.54 + 0.3 * k as f32, k * 2))
                    .collect(),
                secs: 6.0,
                ..Default::default()
            },
        ),
        (
            "mods",
            Script {
                keys: mods,
                secs: 6.0,
                ..Default::default()
            },
        ),
        (
            "clicks",
            Script {
                keys: vec![key(0.3, 1.3, 0), key(0.35, 1.4, 4)],
                clicks: vec![0.05, 2.5, 4.5],
                secs: 7.0,
                ..Default::default()
            },
        ),
        (
            "tempo",
            Script {
                keys: vec![key(0.3, 3.0, 0), key(0.32, 3.1, 2)],
                tempo: vec![(1.0, 150.0), (2.0, 97.0)],
                secs: 6.0,
                ..Default::default()
            },
        ),
    ]
}

impl Script {
    fn last_input(&self) -> f32 {
        self.keys
            .iter()
            .map(|k| k.off)
            .chain(self.clicks.iter().copied())
            .fold(0.0, f32::max)
    }
}

pub fn frame(t: f32) -> u64 {
    (t * SR) as u64
}

/// How to run a script.
#[derive(Clone, Copy)]
pub struct Cfg<'a> {
    pub slot: usize,
    pub seed: u64,
    pub chunk: usize,
    /// Extra no-op commands every this many frames, to move the host's sub-block cuts.
    pub splits: Option<u64>,
    /// Set every param of the module to this normalised value at frame 0.
    pub all: Option<f32>,
    /// Or set just this one.
    pub one: Option<(usize, f32)>,
    pub inst: &'a ModuleEntry,
}

impl Cfg<'static> {
    pub fn new() -> Self {
        Cfg {
            slot: 0,
            seed: 1,
            chunk: 64,
            splits: None,
            all: None,
            one: None,
            inst: &NULL,
        }
    }
}

impl Default for Cfg<'static> {
    fn default() -> Self {
        Self::new()
    }
}

pub struct Run {
    pub tap: Vec<(u64, NoteMsg)>,
    pub l: Vec<f32>,
    pub dropped: (u32, u32),
    pub engine: Engine,
    pub shared: Arc<Shared>,
}

fn commands(entry: &ModuleEntry, s: &Script, cfg: &Cfg) -> Vec<Command> {
    let slot = Slot::Sequencer(cfg.slot as u8);
    let mut v = Vec::new();
    for (i, p) in entry.desc.params.iter().enumerate() {
        let norm = match (cfg.all, cfg.one) {
            (_, Some((k, n))) if k == i => Some(n),
            (Some(n), None) => Some(n),
            _ => None,
        };
        if let Some(n) = norm {
            let n = if p.is_cyclic() { n.min(0.999) } else { n };
            v.push(Command::SetParam {
                addr: ParamAddr {
                    track: 0,
                    slot,
                    param: i as u16,
                },
                norm: n,
                at: Some(0),
            });
        }
    }
    for (k, key) in s.keys.iter().enumerate() {
        let id = NoteId(1 + k as u64);
        v.push(Command::Note {
            track: 0,
            msg: NoteMsg::On {
                id,
                degree: key.degree,
                chroma: 0,
                velocity: 1.0,
                mods: Mods(key.mods),
            },
            at: Some(frame(key.on)),
        });
        v.push(Command::Note {
            track: 0,
            msg: NoteMsg::Off { id },
            at: Some(frame(key.off)),
        });
    }
    for &t in &s.clicks {
        for (dt, phase) in [(0.0, ActionPhase::Press), (0.02, ActionPhase::Release)] {
            v.push(Command::Action {
                track: 0,
                slot,
                phase,
                at: Some(frame(t + dt)),
            });
        }
    }
    for &(t, bpm) in &s.tempo {
        v.push(Command::SetParam {
            addr: ParamAddr {
                track: 0,
                slot: Slot::Host,
                param: TEMPO as u16,
            },
            norm: HOST_PARAMS[TEMPO].to_norm(bpm),
            at: Some(frame(t)),
        });
    }
    if let Some(every) = cfg.splits {
        let mut t = 97;
        while t < frame(s.secs) {
            v.push(Command::Action {
                track: 0,
                slot: Slot::Instrument,
                phase: ActionPhase::Release,
                at: Some(t),
            });
            t += every;
        }
    }
    v
}

pub fn engine_for(entry: &ModuleEntry, cfg: &Cfg) -> Result<(Engine, Arc<Shared>), String> {
    let (mut e, sh) = Engine::new(SR, 1, cfg.inst)?;
    e.set_sequencer(cfg.slot, entry, cfg.seed)?;
    e.enable_tap(TAP_CAP);
    Ok((e, sh))
}

pub fn run(entry: &ModuleEntry, s: &Script, cfg: &Cfg) -> Result<Run, String> {
    let (mut engine, shared) = engine_for(entry, cfg)?;
    for c in commands(entry, s, cfg) {
        engine.push_command(c);
    }
    let n = frame(s.secs) as usize;
    let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
    let c = cfg.chunk.max(1);
    for (a, b) in l.chunks_mut(c).zip(r.chunks_mut(c)) {
        engine.process(a, b);
    }
    let dropped = match engine.poll_reply() {
        Some(Reply::Dropped { events, commands }) => (events, commands),
        _ => (0, 0),
    };
    Ok(Run {
        tap: engine.tap().to_vec(),
        l,
        dropped,
        engine,
        shared,
    })
}

fn fail_start(name: &'static str, e: String) -> Check {
    Check::fail(
        name,
        e,
        "The host could not start the module (Kind::Sequencer, create() must return ModuleInstance::Sequencer).",
    )
}

fn ons(tap: &[(u64, NoteMsg)]) -> Vec<(u64, NoteId)> {
    tap.iter()
        .filter_map(|(t, m)| match m {
            NoteMsg::On { id, .. } => Some((*t, *id)),
            _ => None,
        })
        .collect()
}

fn secs(f: u64) -> String {
    format!("{:.3}s", f as f64 / SR as f64)
}

// ------------------------------------------------------------------ balanced

pub fn balanced(entry: &'static ModuleEntry) -> Check {
    let mut runs = 0;
    let mut sounded = false;
    let variants: [(usize, Option<f32>); 5] = [
        (0, None),
        (0, Some(0.0)),
        (0, Some(1.0)),
        (0, Some(0.5)),
        (1, None),
    ];
    for (name, script) in scenarios() {
        for (slot, all) in variants {
            let cfg = Cfg {
                slot,
                all,
                ..Cfg::new()
            };
            let r = match run(entry, &script, &cfg) {
                Ok(r) => r,
                Err(e) => return fail_start("balanced", e),
            };
            runs += 1;
            let what = format!(
                "scenario {name}, slot {slot}, params {}",
                all.map_or("default".to_string(), |n| format!("all at {n}"))
            );
            if r.tap.len() == TAP_CAP {
                return Check::fail(
                    "balanced",
                    format!("{what}: more than {TAP_CAP} events in {} s", script.secs),
                    "A sequencer that emits an event per sample is a bug (a loop that never advances?).",
                );
            }
            if r.dropped.0 > 0 {
                return Check::fail(
                    "balanced",
                    format!(
                        "{what}: the host dropped {} events (EventSink full)",
                        r.dropped.0
                    ),
                    "The sink holds 64 events per sub-block. Emit fewer at once (spread a burst over \
                     blocks, keep pending notes in your own state) and check `out.push` results.",
                );
            }
            let mut live: HashMap<u64, u64> = HashMap::new();
            let mut last_on = 0;
            for &(t, m) in &r.tap {
                match m {
                    NoteMsg::On { id, .. } => {
                        sounded = true;
                        last_on = last_on.max(t);
                        if let Some(prev) = live.insert(id.0, t) {
                            return Check::fail(
                                "balanced",
                                format!(
                                    "{what}: note id {} started at {} and again at {} with no Off between",
                                    id.0,
                                    secs(prev),
                                    secs(t)
                                ),
                                "Every On needs exactly one Off with the same id before the id is reused. \
                                 Derive ids from the input id (`NoteId::child`) or a counter.",
                            );
                        }
                    }
                    // (the guard consumes a known id: only an unknown Off gets here)
                    NoteMsg::Off { id } if live.remove(&id.0).is_none() => {
                        return Check::fail(
                            "balanced",
                            format!(
                                "{what}: Off for id {} at {} that was never started (or already ended)",
                                id.0,
                                secs(t)
                            ),
                            "Send an Off only for an On you sent, once. A chord must remember which \
                                 children it started (a strum cut short never started its late notes).",
                        );
                    }
                    _ => {}
                }
            }
            if let Some((&id, &t)) = live.iter().min_by_key(|(_, t)| **t) {
                return Check::fail(
                    "balanced",
                    format!(
                        "{what}: stuck note: id {id} started at {} and never ended (all keys and clicks were over by {:.1}s, the run lasted {:.1}s)",
                        secs(t),
                        script.last_input(),
                        script.secs
                    ),
                    "Emit the Off when the key's Off arrives (and when your gate ends). With a hold/latch \
                     feature the second click must release everything.",
                );
            }
            let limit = frame(script.last_input() + TAIL_S);
            if last_on > limit {
                return Check::fail(
                    "balanced",
                    format!(
                        "{what}: still starting notes at {} though the last key/click was at {:.1}s",
                        secs(last_on),
                        script.last_input()
                    ),
                    "With every key up (and no hold engaged) a transforming sequencer goes quiet. \
                     Drop the held notes on their Off.",
                );
            }
        }
    }
    if !sounded {
        return Check::fail(
            "balanced",
            "no notes came out in any scenario",
            "Pass the keys on, transformed: the input slice holds the On/Off events of this sub-block.",
        );
    }
    Check::pass(
        "balanced",
        format!(
            "{runs} runs (6 scenarios x defaults/0/1/0.5, slots 0 and 1): every On has one Off, none stuck, none late"
        ),
    )
}

// ------------------------------------------------------------------ grid

/// Beat position of frame `t` given the script's tempo changes (120 BPM start).
fn beat_at(s: &Script, t: u64) -> f64 {
    let mut tempo = 120.0f64;
    let (mut at, mut beat) = (0u64, 0.0f64);
    for &(ts, bpm) in &s.tempo {
        let f = frame(ts);
        if f > t {
            break;
        }
        beat += (f - at) as f64 * tempo / 60.0 / SR as f64;
        at = f;
        tempo = bpm as f64;
    }
    beat + (t - at) as f64 * tempo / 60.0 / SR as f64
}

fn tempo_at(s: &Script, t: u64) -> f64 {
    s.tempo
        .iter()
        .take_while(|(ts, _)| frame(*ts) <= t)
        .last()
        .map_or(120.0, |p| p.1 as f64)
}

/// Counts of the notes one run explains: `(by a key, on the grid)`; `Err` describes the first stray note.
fn explain(script: &Script, tap: &[(u64, NoteMsg)]) -> Result<(usize, usize), String> {
    let downs: Vec<u64> = script.keys.iter().map(|k| frame(k.on)).collect();
    let window = frame(KEY_WINDOW_S);
    let (mut by_key, mut on_grid) = (0, 0);
    for (t, _) in ons(tap) {
        if downs.iter().any(|&d| t >= d && t - d <= window) {
            by_key += 1;
            continue;
        }
        let beat = beat_at(script, t);
        let fpb = SR as f64 * 60.0 / tempo_at(script, t);
        let best = GRIDS
            .iter()
            .map(|g| ((beat * g - (beat * g).round()).abs() / g * fpb, *g))
            .fold((f64::MAX, 0.0), |a, b| if b.0 < a.0 { b } else { a });
        if best.0 <= GRID_TOL_SAMPLES {
            on_grid += 1;
        } else {
            return Err(format!(
                "a note starts at {} (beat {beat:.4}, {:.0} BPM), {:.1} samples from the nearest grid \
                 point (1/{} of a beat) and more than {:.0} ms after any key-down",
                secs(t),
                tempo_at(script, t),
                best.0,
                best.1 as u32,
                KEY_WINDOW_S * 1000.0
            ));
        }
    }
    Ok((by_key, on_grid))
}

/// Every note that no key just caused must sit on the clock. At the default params
/// that is a failure; with other params it is a warning, because a param may
/// legitimately free the clock (a tombola's QUANT = off).
pub fn grid(entry: &'static ModuleEntry) -> Check {
    let (mut checked, mut on_grid, mut by_key) = (0, 0, 0);
    for (name, script) in scenarios() {
        let r = match run(entry, &script, &Cfg::new()) {
            Ok(r) => r,
            Err(e) => return fail_start("grid", e),
        };
        match explain(&script, &r.tap) {
            Ok((k, g)) => {
                by_key += k;
                on_grid += g;
                checked += k + g;
            }
            Err(e) => {
                return Check::fail(
                    "grid",
                    format!("scenario {name}, default params: {e}"),
                    "A note that no key just caused must sit on the clock: derive its time from \
                     `ctx.transport` (`frame_of_beat` for the grid point; fire at `ceil(x - 1e-6)`), \
                     not from a counter of samples or blocks, and not from your own tempo.",
                );
            }
        }
    }
    if checked == 0 {
        return Check::fail("grid", "no notes to check", "The module emitted no notes.");
    }
    // the other params, one at a time over their range (and all at the extremes)
    let sc = scenarios();
    let mut stray = None;
    let mut variants: Vec<(String, Cfg)> = vec![
        (
            "all params at 0".into(),
            Cfg {
                all: Some(0.0),
                ..Cfg::new()
            },
        ),
        (
            "all params at 1".into(),
            Cfg {
                all: Some(1.0),
                ..Cfg::new()
            },
        ),
    ];
    for (i, p) in entry.desc.params.iter().enumerate() {
        for pt in crate::checks::sweep_points(p) {
            variants.push((
                format!("{} at {pt}", p.name),
                Cfg {
                    one: Some((i, pt)),
                    ..Cfg::new()
                },
            ));
        }
    }
    'outer: for (label, cfg) in &variants {
        for (name, script) in sc
            .iter()
            .filter(|(n, _)| ["single", "chord", "tempo"].contains(n))
        {
            if let Ok(r) = run(entry, script, cfg)
                && let Err(e) = explain(script, &r.tap)
            {
                stray = Some(format!("scenario {name}, {label}: {e}"));
                break 'outer;
            }
        }
    }
    let summary = format!(
        "{checked} notes at default params: {by_key} within {:.0} ms of a key-down, {on_grid} on the beat grid (<= {GRID_TOL_SAMPLES} samples) through tempo changes",
        KEY_WINDOW_S * 1000.0
    );
    if let Some(e) = stray {
        return Check {
            status: Status::Warn,
            summary: format!("{summary}; but {e}"),
            fix: "Fine if that param is meant to free the clock (a quantise switch set to off). \
                  Otherwise a note is off the clock at some param value: see the rule above."
                .into(),
            ..Check::pass("grid", "")
        };
    }
    Check::pass("grid", summary)
}

// ------------------------------------------------------------------ params

pub fn params(entry: &'static ModuleEntry) -> Check {
    let d = entry.desc;
    let sc = scenarios();
    let mut base = Vec::new();
    for (_, s) in &sc {
        match run(entry, s, &Cfg::new()) {
            Ok(r) => base.push(r.tap),
            Err(e) => return fail_start("params", e),
        }
    }
    let mut dead = Vec::new();
    let mut lines = Vec::new();
    for (i, p) in d.params.iter().enumerate() {
        let mut changed = 0;
        for pt in crate::checks::sweep_points(p) {
            for ((_, s), b) in sc.iter().zip(&base) {
                let cfg = Cfg {
                    one: Some((i, pt)),
                    ..Cfg::new()
                };
                if run(entry, s, &cfg).is_ok_and(|r| &r.tap != b) {
                    changed += 1;
                }
            }
        }
        if changed == 0 {
            dead.push(p.name);
        } else {
            lines.push(format!("{}: {changed} variations", p.name));
        }
    }
    if !dead.is_empty() {
        return Check::fail(
            "params",
            format!(
                "{} changes no note (time, pitch, velocity or id) in any scenario at any value",
                dead.join(", ")
            ),
            "Wire the param into `process`, or widen its range. A param that only matters in a \
             state the scenarios never reach (single key, chord, taps, modifiers, clicks, tempo \
             change) can read as dead: say so in the track file and make the scenario reach it.",
        );
    }
    Check::pass("params", lines.join(" | "))
}

// ------------------------------------------------------------------ chunks / determinism

fn first_diff(a: &[(u64, NoteMsg)], b: &[(u64, NoteMsg)]) -> Option<String> {
    for (i, (x, y)) in a.iter().zip(b).enumerate() {
        if x != y {
            return Some(format!(
                "event #{i}: {} {:?} vs {} {:?}",
                secs(x.0),
                x.1,
                secs(y.0),
                y.1
            ));
        }
    }
    (a.len() != b.len()).then(|| format!("{} events vs {}", a.len(), b.len()))
}

pub fn chunks(entry: &'static ModuleEntry) -> Check {
    let mut checked = 0;
    for (name, script) in scenarios() {
        let reference = match run(
            entry,
            &script,
            &Cfg {
                inst: saw(),
                ..Cfg::new()
            },
        ) {
            Ok(r) => r,
            Err(e) => return fail_start("chunks", e),
        };
        let peak = reference
            .l
            .iter()
            .fold(0.0f32, |m, x| m.max(x.abs()))
            .max(1e-6);
        for (chunk, splits) in [
            (1usize, None),
            (333, None),
            (4096, None),
            (64, Some(331)),
            (1000, Some(97)),
        ] {
            let cfg = Cfg {
                chunk,
                splits,
                inst: saw(),
                ..Cfg::new()
            };
            let r = match run(entry, &script, &cfg) {
                Ok(r) => r,
                Err(e) => return fail_start("chunks", e),
            };
            checked += 1;
            if let Some(d) = first_diff(&reference.tap, &r.tap) {
                return Check::fail(
                    "chunks",
                    format!(
                        "scenario {name}: the notes differ when the host splits blocks differently \
                         (callback {chunk}{}): {d}",
                        splits.map_or(String::new(), |e| format!(", a split every {e} frames"))
                    ),
                    "Output must not depend on how the host cuts `process` calls. Advance state by \
                     `ctx.frames` (not once per call), place events from absolute time \
                     (`transport.sample_pos`, `frame_of_beat`), keep pending events across blocks in your \
                     own state, and handle input events in time order with the steps they interleave with.",
                );
            }
            let worst = reference
                .l
                .iter()
                .zip(&r.l)
                .fold(0.0f32, |m, (a, b)| m.max((a - b).abs()));
            if worst > crate::checks::CHUNK_TOL * peak {
                return Check::fail(
                    "chunks",
                    format!(
                        "scenario {name}: same notes but the audio differs by {worst} (callback {chunk})"
                    ),
                    "The notes were identical, so this is the host or the instrument: report it.",
                );
            }
        }
    }
    Check::pass(
        "chunks",
        format!(
            "{checked} runs (callbacks of 1/333/4096/64/1000 frames, forced sub-block splits): the same notes at the same samples"
        ),
    )
}

pub fn determinism(entry: &'static ModuleEntry) -> Check {
    let mut n = 0;
    for (name, script) in scenarios() {
        for all in [None, Some(0.7)] {
            let cfg = Cfg {
                all,
                seed: 42,
                ..Cfg::new()
            };
            let (a, b) = match (run(entry, &script, &cfg), run(entry, &script, &cfg)) {
                (Ok(a), Ok(b)) => (a, b),
                (Err(e), _) | (_, Err(e)) => return fail_start("determinism", e),
            };
            n += a.tap.len();
            if let Some(d) = first_diff(&a.tap, &b.tap) {
                return Check::fail(
                    "determinism",
                    format!(
                        "scenario {name}: two fresh instances with the same seed and input played different notes: {d}"
                    ),
                    "Replays must be exact: no wall clock, no global/static state, no `HashMap` iteration \
                     order, no uninitialised state. All randomness comes from `InitCtx.seed` (keep an RNG \
                     in your struct, seed it in `create`).",
                );
            }
        }
    }
    Check::pass(
        "determinism",
        format!("{n} notes identical across fresh instances with the same seed"),
    )
}

// ------------------------------------------------------------------ realtime / cpu

pub fn realtime(entry: &'static ModuleEntry) -> Check {
    if !alloc::installed() {
        return Check::fail(
            "realtime",
            "the counting allocator is not installed in this binary",
            "Add `#[global_allocator] static A: oqo_harness::alloc::CountingAlloc = \
             oqo_harness::alloc::CountingAlloc;` to the test/bin that calls the harness.",
        );
    }
    let mut total = (0usize, 0usize);
    for (_, script) in scenarios() {
        for all in [None, Some(0.0), Some(1.0)] {
            let cfg = Cfg {
                all,
                inst: saw(),
                ..Cfg::new()
            };
            let (mut engine, _sh) = match engine_for(entry, &cfg) {
                Ok(e) => e,
                Err(e) => return fail_start("realtime", e),
            };
            let mut cmds = commands(entry, &script, &cfg).into_iter();
            let ((), n, bytes) = alloc::count(|| {
                for c in cmds.by_ref() {
                    engine.push_command(c);
                }
                let (mut l, mut r) = ([0.0f32; 64], [0.0f32; 64]);
                for _ in 0..frame(script.secs) / 64 {
                    engine.process(&mut l, &mut r);
                }
            });
            drop(cmds); // (the script's own storage is freed outside the guard)
            total.0 += n;
            total.1 += bytes;
        }
    }
    if total.0 > 0 {
        return Check::fail(
            "realtime",
            format!(
                "{} allocations/frees ({} bytes) inside process/reset",
                total.0, total.1
            ),
            "The audio thread must not allocate or free. Typical culprits: Vec::new/push/collect/clone, \
             Box::new, format!, dropping a Vec. Use fixed-size arrays in your struct (the host gives you \
             an EventSink of fixed capacity) and allocate in create().",
        );
    }
    Check::pass(
        "realtime",
        "no allocation or free in process/reset (6 scenarios x 3 param settings, 64-frame callbacks, with the saw)",
    )
}

pub fn cpu(entry: &'static ModuleEntry) -> Check {
    let (_, script) = scenarios().swap_remove(1); // chord
    let time = |with: bool| -> Result<f64, String> {
        let mut best = f64::MAX;
        for _ in 0..3 {
            let cfg = Cfg {
                inst: &NULL,
                ..Cfg::new()
            };
            let (mut engine, _sh) = if with {
                engine_for(entry, &cfg)?
            } else {
                Engine::new(SR, 1, &NULL).map(|(mut e, s)| {
                    e.enable_tap(TAP_CAP);
                    (e, s)
                })?
            };
            for c in commands(entry, &script, &cfg) {
                if with
                    || !matches!(c, Command::SetParam { addr, .. } if matches!(addr.slot, Slot::Sequencer(_)))
                {
                    engine.push_command(c);
                }
            }
            let (mut l, mut r) = ([0.0f32; 64], [0.0f32; 64]);
            let t = Instant::now();
            for _ in 0..frame(script.secs) / 64 {
                engine.process(&mut l, &mut r);
            }
            best = best.min(t.elapsed().as_secs_f64());
        }
        Ok(best)
    };
    match (time(true), time(false)) {
        (Ok(a), Ok(b)) => {
            let pct = (a - b).max(0.0) / script.secs as f64 * 100.0;
            let summary =
                format!("{pct:.3}% of a core at 48 kHz for the sequencer, budget {CPU_PCT}%");
            if pct > CPU_PCT {
                return Check::fail(
                    "cpu",
                    summary,
                    "A sequencer should cost almost nothing. Look for per-block work that scales with the \
                     number of notes squared, or sorting/searching on every sample.",
                );
            }
            Check::pass("cpu", summary)
        }
        (Err(e), _) | (_, Err(e)) => fail_start("cpu", e),
    }
}

// ------------------------------------------------------------------ view

/// (name, caption, params all set to, keys held (degrees), seconds held (None = until the end)).
type StateSpec = (
    &'static str,
    &'static str,
    Option<f32>,
    &'static [i16],
    Option<f32>,
);
pub const STATES: [StateSpec; 4] = [
    (
        "silent",
        "no keys, params at defaults: the module's view with nothing to show",
        None,
        &[],
        None,
    ),
    (
        "playing",
        "three keys held for 0.9 s, params at defaults, in front of the saw: the view while it works",
        None,
        &[0, 2, 4],
        None,
    ),
    (
        "params-high",
        "three keys held, every param at 0.8: the params' extreme look",
        Some(0.8),
        &[0, 2, 4],
        None,
    ),
    (
        "released",
        "0.3 s after the keys went up: what the view shows when the input ends",
        None,
        &[0, 2, 4],
        Some(0.6),
    ),
];

pub fn caption(stem: &str) -> Option<&'static str> {
    STATES.iter().find(|s| s.0 == stem).map(|s| s.1)
}

fn view_script(keys: &[i16], hold: Option<f32>) -> Script {
    Script {
        keys: keys
            .iter()
            .enumerate()
            .map(|(k, &d)| key(0.05 + 0.002 * k as f32, 0.05 + hold.unwrap_or(0.9), d))
            .collect(),
        secs: if hold.is_some() { 0.9 } else { 0.95 },
        ..Default::default()
    }
}

pub fn view(entry: &'static ModuleEntry, out_dir: Option<&Path>) -> (Check, Vec<PathBuf>) {
    let mut files = Vec::new();
    let c = guarded("view", || {
        let d = entry.desc;
        let plain: Vec<f32> = d.params.iter().map(|p| p.default).collect();
        let mut view = (entry.view)();
        for (w, h) in [(92, 9), (30, 4), (8, 3), (3, 1), (1, 1), (0, 0), (200, 60)] {
            for (label, words) in [("idle", 0.0f32), ("busy", 0.5)] {
                let tel = Telemetry {
                    words: [words; TELEMETRY_WORDS],
                };
                let host = HostTelemetry::default();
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
                if catch_unwind(AssertUnwindSafe(|| view.draw(&ctx, &mut rec))).is_err() {
                    return Check::fail(
                        "view",
                        format!("View::draw panicked on a {w}x{h} canvas ({label} telemetry)"),
                        "Guard small canvases (`if w < 8 || h < 3 { return }`), avoid unwrap, division by \
                         zero and `usize` subtraction that can underflow, and index telemetry/params \
                         only within their length.",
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

        // the app's own screen in four states, the module in slot 0 in front of the saw
        let np = saw().desc.params.len();
        let mut states = Vec::new();
        for (name, _, norm, keys, hold) in STATES {
            let cfg = Cfg {
                all: norm,
                inst: saw(),
                ..Cfg::new()
            };
            let r = match run(entry, &view_script(keys, hold), &cfg) {
                Ok(r) => r,
                Err(e) => return fail_start("view", e),
            };
            let mut session = Session::with_sequencers(saw().desc, [Some(d), None]);
            if let Some(n) = norm {
                session.seq_norm[0].iter_mut().for_each(|v| *v = n);
            }
            if let Some(i) = session
                .pages
                .iter()
                .position(|p| p.slot == Slot::Sequencer(0))
            {
                session.page = i;
            }
            let snap = r.shared.snapshot(np, HOST_PARAMS.len());
            states.push((name, session, snap));
        }
        let mut views = Views {
            inst: (saw().view)(),
            seq: [Some((entry.view)()), None],
            fx: [None, None, None],
            mods: [None, None, None],
            ids: None,
            turn: Default::default(),
        };
        let mut scenes = Vec::new();
        for (name, session, snap) in &states {
            let hud = Hud {
                lines: vec![format!("harness state: {name}")],
            };
            match catch_unwind(AssertUnwindSafe(|| {
                ui::build_views(session, snap, &mut views, 0.5, 0.016, &hud)
            })) {
                Ok(s) => scenes.push(s),
                Err(_) => {
                    return Check::fail(
                        "view",
                        format!("View::draw panicked in state {name}"),
                        "See the panic message above; the view runs on the UI thread.",
                    );
                }
            }
        }
        let sigs: Vec<_> = scenes.iter().map(stage_signature).collect();
        let inks: Vec<usize> = sigs.iter().map(|s| s.0).collect();
        if inks.iter().all(|&n| n == 0) {
            return Check::fail(
                "view",
                "the stage is empty in every state (idle, playing, params high, released)",
                "View::draw must draw something: canvas.text(...) / canvas.dot(...). See crates/oqo-mod-arp/src/view.rs.",
            );
        }
        let mut png_note = String::new();
        if let Some(dir) = out_dir {
            match headless_device() {
                Some((dev, q, _)) => {
                    let (w, h) = (1280u32, 720u32);
                    let mut r = Renderer::new(dev, q, wgpu::TextureFormat::Rgba8Unorm, w, h);
                    let _ = std::fs::create_dir_all(dir);
                    for ((name, _, _), sc) in states.iter().zip(&scenes) {
                        let rgba = r.render_to_rgba(sc, 0.5);
                        let p = dir.join(format!("view-{name}.png"));
                        if write_png(&p, w, h, &rgba).is_ok() {
                            files.push(p);
                        }
                    }
                }
                None => png_note = " (no GPU adapter: PNGs skipped)".into(),
            }
        }
        let summary = format!(
            "draws at 7 canvas sizes; stage cells lit idle/playing/params-high/released = {}/{}/{}/{}{png_note}",
            inks[0], inks[1], inks[2], inks[3]
        );
        if sigs.windows(2).all(|w| w[0].1 == w[1].1) {
            return Check {
                status: Status::Warn,
                fix: "The stage looks identical idle and while it works: the view ignores telemetry and \
                      params. Draw from ctx.params and ctx.telemetry so it moves with the notes."
                    .into(),
                ..Check::pass("view", summary)
            };
        }
        Check::pass("view", summary)
    });
    (c, files)
}

// ------------------------------------------------------------------ demo wav

/// Chord, arp-friendly holds and taps through the real saw, default params then
/// everything at 0.7: to listen to.
pub fn demo_wav(entry: &'static ModuleEntry, dir: &Path) -> std::io::Result<Option<PathBuf>> {
    let (mut l, mut r_) = (Vec::new(), Vec::new());
    for (name, script) in scenarios() {
        if !["chord", "taps", "mods"].contains(&name) {
            continue;
        }
        for all in [None, Some(0.7)] {
            let cfg = Cfg {
                all,
                inst: saw(),
                ..Cfg::new()
            };
            let Ok(run) = run(entry, &script, &cfg) else {
                return Ok(None);
            };
            l.extend_from_slice(&run.l);
        }
    }
    r_.extend_from_slice(&l);
    std::fs::create_dir_all(dir)?;
    let path = dir.join("demo.wav");
    analysis::write_wav(&path, &l, &r_, SR as u32)
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    Ok(Some(path))
}
