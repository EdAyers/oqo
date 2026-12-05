//! Checks for modulator modules. A modulator is called once per 64-frame cell by the
//! host and returns one control value, so most checks drive the module directly with
//! exact control of params, tempo, clicks and how the cell is cut; the real-time, view
//! and demo checks run it inside the real engine, aimed at the saw's CUTOFF.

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

/// Cost budget: percent of one core at 48 kHz.
pub const CPU_PCT: f64 = 0.5;
/// Largest difference in the value at a cell's end allowed between cutting the cell up
/// in different ways (the module must advance by `ctx.frames`, not once per call).
pub const CHUNK_TOL: f32 = 1e-3;
/// A value that never moves by this much in 4 s is a constant, not a modulator.
pub const MIN_MOTION: f32 = 0.1;

const CELL: usize = MAX_BLOCK;

fn polarity(desc: &ModuleDesc) -> (f32, f32) {
    match desc.kind {
        Kind::Modulator {
            polarity: Polarity::Unipolar,
            ..
        } => (0.0, 1.0),
        _ => (-1.0, 1.0),
    }
}

// ------------------------------------------------------------------ the direct driver

/// One scenario: params (normalised), tempo changes, clicks, and how each cell is cut.
#[derive(Clone, Debug)]
pub struct Run {
    pub norms: Vec<f32>,
    /// `(cell, bpm)` tempo changes (the first entry is the starting tempo).
    pub tempo: Vec<(usize, f32)>,
    /// Cells on which a click starts (it is released two cells later).
    pub clicks: Vec<usize>,
    pub cells: usize,
    /// Frames per `process` call within a cell (they sum to 64).
    pub split: Vec<usize>,
    pub seed: u64,
}

impl Run {
    pub fn new(desc: &ModuleDesc) -> Self {
        Run {
            norms: desc.params.iter().map(ParamDesc::default_norm).collect(),
            tempo: vec![(0, 120.0)],
            clicks: vec![],
            cells: 750,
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

/// Values at the end of each cell, and every telemetry word seen (for finiteness).
pub struct Out {
    pub values: Vec<f32>,
    pub finite_tel: bool,
}

pub fn drive(entry: &ModuleEntry, run: &Run) -> Result<Out, String> {
    let ModuleInstance::Modulator(mut m) = (entry.create)(&InitCtx {
        sample_rate: SR,
        seed: run.seed,
    }) else {
        return Err(format!(
            "{}: create() did not return a modulator",
            entry.desc.id
        ));
    };
    let plain: Vec<Ramp> = entry
        .desc
        .params
        .iter()
        .zip(&run.norms)
        .map(|(d, &n)| Ramp::flat(d.to_plain(n)))
        .collect();
    let scale = Scale {
        base: 48,
        mask: 0xfff,
    };
    // the beat at each cell's start is accumulated per cell (exact, the same for every cut);
    // inside a cell it is the start plus the offset, as the engine computes it
    let (mut beat, mut bpm, mut t) = (0.0f64, 120.0f32, 0usize);
    let mut tel = Telemetry::default();
    let mut values = Vec::with_capacity(run.cells);
    let mut finite_tel = true;
    let mut v = 0.0;
    for cell in 0..run.cells {
        if let Some(&(_, b)) = run.tempo.iter().rev().find(|(c, _)| *c <= cell) {
            bpm = b;
        }
        let mut click = Vec::new();
        if run.clicks.contains(&cell) {
            click.push(ActionEvent {
                offset: 0,
                phase: ActionPhase::Press,
            });
        }
        if cell >= 2 && run.clicks.contains(&(cell - 2)) {
            click.push(ActionEvent {
                offset: 0,
                phase: ActionPhase::Release,
            });
        }
        // a Release nobody pressed must be ignored
        if cell % 97 == 5 {
            click.push(ActionEvent {
                offset: 0,
                phase: ActionPhase::Release,
            });
        }
        let fpb = 60.0 / bpm as f64 * SR as f64;
        let mut at = 0usize;
        for (k, &frames) in run.split.iter().enumerate() {
            let tp = Transport {
                sample_pos: t as u64,
                beat: beat + at as f64 / fpb,
                tempo_bpm: bpm,
                playing: true,
                beats_per_bar: 4,
            };
            let ctx = ProcessCtx {
                frames,
                sample_rate: SR,
                transport: &tp,
                scale: &scale,
            };
            let pb = ParamBlock { values: &plain };
            let acts: &[ActionEvent] = if k == 0 { &click } else { &[] };
            v = m.process(&ctx, &pb, &[], None, acts, &mut tel);
            t += frames;
            at += frames;
        }
        beat += CELL as f64 / fpb;
        finite_tel &= tel.words.iter().all(|w| w.is_finite());
        values.push(v);
    }
    Ok(Out { values, finite_tel })
}

fn fail_start(name: &'static str, e: String) -> Check {
    Check::fail(name, e, "The host could not start the module.")
}

/// The scenario set: defaults, every param all-0 / all-1 / all-0.5, and every choice of
/// every stepped param (others at default), at a few tempos, with clicks.
fn contexts(desc: &ModuleDesc) -> Vec<(String, Run)> {
    let base = Run::new(desc).with(|r| r.clicks = vec![100, 300, 301]);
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
    // tempo extremes and a change while running
    for (name, tempo) in [
        ("40 bpm", vec![(0, 40.0)]),
        ("240 bpm", vec![(0, 240.0)]),
        ("tempo change", vec![(0, 120.0), (200, 175.0), (400, 66.0)]),
    ] {
        v.push((name.to_string(), base.with(|r| r.tempo = tempo)));
    }
    v
}

// ------------------------------------------------------------------ checks

pub fn range(entry: &'static ModuleEntry) -> Check {
    let (lo, hi) = polarity(entry.desc);
    let mut n = 0;
    for (name, run) in contexts(entry.desc) {
        let out = match drive(entry, &run) {
            Ok(o) => o,
            Err(e) => return fail_start("range", e),
        };
        n += out.values.len();
        if !out.finite_tel {
            return Check::fail(
                "range",
                format!("{name}: a telemetry word is NaN or infinite"),
                "Telemetry words are plain f32 the view reads: keep them finite.",
            );
        }
        if let Some((cell, v)) = out
            .values
            .iter()
            .copied()
            .enumerate()
            .find(|(_, v)| !v.is_finite() || *v < lo - 1e-4 || *v > hi + 1e-4)
        {
            return Check::fail(
                "range",
                format!("{name}: cell {cell} returned {v}, outside {lo}..{hi} (or not finite)"),
                "A modulator returns one value per cell in its polarity's range (-1..1 bipolar, \
                 0..1 unipolar); the host multiplies it by the depth. Clamp it, and keep NaN/inf \
                 out (check divisions, log of 0).",
            );
        }
    }
    Check::pass(
        "range",
        format!(
            "{n} cells over {} scenarios: finite, within {lo}..{hi}",
            contexts(entry.desc).len()
        ),
    )
}

pub fn moves(entry: &'static ModuleEntry) -> Check {
    let out = match drive(entry, &Run::new(entry.desc)) {
        Ok(o) => o,
        Err(e) => return fail_start("moves", e),
    };
    let (mn, mx) = out
        .values
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
    let summary =
        format!("at defaults the value spans {mn:.2}..{mx:.2} over 4 s (needs ≥ {MIN_MOTION})");
    if mx - mn < MIN_MOTION {
        return Check::fail(
            "moves",
            summary,
            "At default params the modulator is (nearly) constant: a modulator that does nothing \
             until a param is moved is a dead strip. Make the defaults move.",
        );
    }
    Check::pass("moves", summary)
}

pub fn params(entry: &'static ModuleEntry) -> Check {
    let d = entry.desc;
    let ctxs = contexts(d);
    // contexts that change one stepped param keep the others at default: a param that
    // only matters in some mode (RATE while SYNC is FREE) is alive in that context
    let mut dead = Vec::new();
    for (i, p) in d.params.iter().enumerate() {
        let mut alive = false;
        for (_, base) in ctxs.iter().filter(|(n, _)| {
            n == "defaults"
                || d.params
                    .iter()
                    .any(|q| matches!(q.kind, ParamKind::Stepped { .. }) && n.starts_with(q.name))
        }) {
            let runs: Vec<Vec<f32>> = [0.0f32, 0.5, 1.0]
                .iter()
                .filter_map(|&n| {
                    let r = base.with(|r| r.norms[i] = n);
                    drive(entry, &r).ok().map(|o| o.values)
                })
                .collect();
            let moved = runs.iter().enumerate().any(|(a, x)| {
                runs[a + 1..].iter().any(|y| {
                    x.iter()
                        .zip(y)
                        .map(|(p, q)| (p - q).abs())
                        .fold(0.0, f32::max)
                        > 0.02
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
            "Every strip must do something audible. Wire the param into `process` (read it with \
             `params.get(i)`, or `params.index(i)` for stepped), or remove it.",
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

pub fn determinism(entry: &'static ModuleEntry) -> Check {
    for (name, run) in contexts(entry.desc) {
        match (drive(entry, &run), drive(entry, &run)) {
            (Ok(a), Ok(b)) => {
                if let Some(i) =
                    (0..a.values.len()).find(|&i| a.values[i].to_bits() != b.values[i].to_bits())
                {
                    return Check::fail(
                        "determinism",
                        format!(
                            "{name}: two fresh instances with the same seed differ at cell {i}: {} vs {}",
                            a.values[i], b.values[i]
                        ),
                        "Replays must be exact: no wall clock, no global/static state, no HashMap order. \
                         All randomness comes from `InitCtx.seed` (keep an RNG in your struct, seed it in `create`).",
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

pub fn chunks(entry: &'static ModuleEntry) -> Check {
    let splits: [&[usize]; 5] = [&[1; 64], &[37, 27], &[7, 57], &[32, 32], &[63, 1]];
    let mut n = 0;
    for (name, run) in contexts(entry.desc) {
        let reference = match drive(entry, &run) {
            Ok(o) => o.values,
            Err(e) => return fail_start("chunks", e),
        };
        for split in splits {
            let cut = match drive(entry, &run.with(|r| r.split = split.to_vec())) {
                Ok(o) => o.values,
                Err(e) => return fail_start("chunks", e),
            };
            n += cut.len();
            // a handful of cells may differ: a cycle boundary that falls exactly on a cell end
            // can land either side of it (a sample-and-hold steps one cell early or late)
            let bad = reference
                .iter()
                .zip(&cut)
                .filter(|(a, b)| (**a - **b).abs() > CHUNK_TOL)
                .count();
            if bad * 50 > cut.len()
                && let Some((i, (a, b))) = reference
                    .iter()
                    .zip(&cut)
                    .enumerate()
                    .find(|(_, (a, b))| (*a - *b).abs() > CHUNK_TOL)
            {
                return Check::fail(
                    "chunks",
                    format!(
                        "{name}: {bad} of {} cells end differently; cell {i} ends at {a:.4} when called once with 64 frames but {b:.4} when called in pieces of {split:?}",
                        cut.len()
                    ),
                    "`process` takes any 1..=64 frames and must advance its state by `ctx.frames` (phase += rate * \
                     frames / sr), never once per call; read the clock from `ctx.transport.beat` (the start of \
                     this call), not from a counter of calls.",
                );
            }
        }
    }
    Check::pass(
        "chunks",
        format!(
            "{n} cells: the same end-of-cell value for cells cut into 64 x 1, 37+27, 7+57, 32+32, 63+1 frames"
        ),
    )
}

/// The saw with the modulator in slot 0 aimed at its CUTOFF.
fn track(entry: &'static ModuleEntry) -> Track {
    let saw = oqo_modules::find("saw").expect("the saw is registered");
    Track::new(saw).with_mods([Some(entry), None, None])
}

fn aim(engine: &mut oqo_engine::Engine, depth: f32) {
    engine.push_command(Command::SetMod {
        track: 0,
        slot: 0,
        target: Some(ParamAddr {
            track: 0,
            slot: Slot::Instrument,
            param: 0,
        }),
        depth,
    });
}

fn note(engine: &mut oqo_engine::Engine, id: u64, degree: i16) {
    engine.push_command(Command::Note {
        track: 0,
        msg: NoteMsg::On {
            id: NoteId(id),
            degree,
            chroma: 0,
            velocity: 1.0,
            mods: Mods::default(),
        },
        at: Some(0),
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
    let mut total = (0usize, 0usize);
    for norm in [None, Some(0.0), Some(1.0)] {
        let (mut engine, _sh) = match track(entry).engine(SR) {
            Ok(e) => e,
            Err(e) => return fail_start("realtime", e),
        };
        aim(&mut engine, 0.5);
        note(&mut engine, 1, 0);
        // params moved mid-run, a click, and a tempo change, all inside the guard
        let mut cmds: Vec<Command> = Vec::new();
        for (i, p) in d.params.iter().enumerate() {
            cmds.push(Command::SetParam {
                addr: ParamAddr {
                    track: 0,
                    slot: Slot::Modulator(0),
                    param: i as u16,
                },
                norm: norm.unwrap_or(p.default_norm()),
                at: Some(1000 + 50 * i as u64),
            });
        }
        for phase in [ActionPhase::Press, ActionPhase::Release] {
            cmds.push(Command::Action {
                track: 0,
                slot: Slot::Modulator(0),
                phase,
                at: Some(40_000),
            });
        }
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
        total.0 += n;
        total.1 += bytes;
    }
    if total.0 > 0 {
        return Check::fail(
            "realtime",
            format!(
                "{} allocations/frees ({} bytes) inside process/reset",
                total.0, total.1
            ),
            "The audio thread must not allocate or free. Typical culprits: Vec::new/push/collect/clone, \
             Box::new, format!, dropping a Vec. Use fixed-size arrays in your struct and allocate in create().",
        );
    }
    Check::pass(
        "realtime",
        "no allocation or free in process/reset (3 param settings, params moved and clicks mid-run, aimed at the saw)",
    )
}

pub fn cpu(entry: &'static ModuleEntry) -> Check {
    let run = Run::new(entry.desc).with(|r| r.cells = 5_000);
    let mut best = f64::MAX;
    for _ in 0..3 {
        let t = Instant::now();
        let out = match drive(entry, &run) {
            Ok(o) => o,
            Err(e) => return fail_start("cpu", e),
        };
        std::hint::black_box(&out.values);
        best = best.min(t.elapsed().as_secs_f64());
    }
    // one cell is 64 / 48000 s of audio
    let pct = best / (run.cells as f64 * CELL as f64 / SR as f64) * 100.0;
    let summary = format!("{pct:.4}% of a core at 48 kHz, budget {CPU_PCT}%");
    if pct > CPU_PCT {
        return Check::fail(
            "cpu",
            summary,
            "A modulator runs once per 64 frames: it should cost almost nothing. Look for per-call loops \
             over many iterations or transcendental functions in a loop.",
        );
    }
    Check::pass("cpu", summary)
}

// ------------------------------------------------------------------ view

/// File stems of the PNGs (`view-<name>.png`) and what they show.
pub fn caption(stem: &str) -> Option<&'static str> {
    Some(match stem {
        "mod-page-a" => "the modulator's page in the app, aimed at the saw's CUTOFF, 0.7 s in",
        "mod-page-b" => "the same page 0.3 s later: the picture must have moved",
        "mod-routing" => "shift held on that page: its ROUTING (target, depth) with the live value",
        _ => return None,
    })
}

fn stage_ink(scene: &oqo_gfx::scene::Scene) -> (usize, Vec<(char, u8)>) {
    // the modulator draws under the host's header line: look at rows 1.. of the stage
    let (x0, y0, w, h) = ui::STAGE;
    let mut sig = Vec::new();
    let mut ink = 0;
    for y in y0 + 1..y0 + h {
        for x in x0..x0 + w {
            let c = scene.cells[y * oqo_gfx::scene::COLS + x];
            ink += (c.dots != 0 || (c.ch != ' ' && c.ch != '\0' && c.glyph > 0.0)) as usize;
            sig.push((c.ch, c.dots));
        }
    }
    (ink, sig)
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
        for (w, h) in [(92, 8), (30, 4), (8, 3), (3, 1), (1, 1), (0, 0), (200, 60)] {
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
                        "Guard small canvases (`if w < 8 || h < 3 { return }`), avoid unwrap, division by \
                         zero and `usize` subtraction that can underflow, and index telemetry/params only \
                         within their length.",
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
        // the real screen: aim the modulator with the shortcut, turn to its page, hold shift
        let t = track(entry);
        let mut b = Builder::default();
        b.key(50.0, Key::Z, true);
        b.key(100.0, Key::Digit1, true);
        b.drag(150.0, 100.0, &[(1, 0.1, 0.5)], &[(1, 0.1, 0.5)]);
        b.key(400.0, Key::Digit1, false);
        b.tap(500.0, Key::Right, 30.0);
        b.key(1200.0, Key::LeftShift, true);
        b.key(1700.0, Key::LeftShift, false);
        b.tap(1900.0, Key::Backspace, 10.0); // (resets the page: just something to end on)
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
            lines: vec!["harness: modulator".into()],
        };
        let mut shots: Vec<(&str, oqo_gfx::scene::Scene)> = Vec::new();
        let mut prev = 0.0;
        let mut found = [false; 3];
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
            let want = [
                (0.65, "mod-page-a"),
                (0.95, "mod-page-b"),
                (1.45, "mod-routing"),
            ];
            for (k, (at, name)) in want.iter().enumerate() {
                if !found[k] && s.secs >= *at - 1e-6 {
                    found[k] = true;
                    shots.push((name, scene_clone(&scene)));
                }
            }
        }
        if shots.len() < 3 {
            return Check::fail(
                "view",
                "the scripted session did not reach all three screens",
                "harness bug",
            );
        }
        let (a, bb) = (stage_ink(&shots[0].1), stage_ink(&shots[1].1));
        if a.0 == 0 && bb.0 == 0 {
            return Check::fail(
                "view",
                "the modulator's stage is empty (nothing under the host's header line)",
                "View::draw must draw something: canvas.text(...) / canvas.dot(...). See the template's view.rs.",
            );
        }
        let mut png_note = String::new();
        if let Some(dir) = out_dir {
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
            "draws at 7 canvas sizes; stage cells lit at 0.7 s / 1.0 s = {}/{}{png_note}",
            a.0, bb.0
        );
        if a.1 == bb.1 {
            return Check {
                status: Status::Warn,
                fix: "The stage looks identical 0.3 s apart while the modulator runs: the view ignores the \
                      telemetry or params that move. Draw from ctx.telemetry (the value, the phase) so it \
                      moves with the signal."
                    .into(),
                ..Check::pass("view", summary)
            };
        }
        Check::pass("view", summary)
    });
    (c, files)
}

fn scene_clone(s: &oqo_gfx::scene::Scene) -> oqo_gfx::scene::Scene {
    oqo_gfx::scene::Scene {
        cells: s.cells.clone(),
        mode: s.mode,
        pulse: s.pulse,
    }
}

/// `demo.wav`: a held chord through the saw with the modulator on its cutoff, then every
/// param of the modulator pushed to 0.8 in turn: for Ed to listen to.
pub fn demo_wav(entry: &'static ModuleEntry, dir: &Path) -> std::io::Result<Option<PathBuf>> {
    let Ok((mut e, _)) = track(entry).engine(SR) else {
        return Ok(None);
    };
    aim(&mut e, 0.4);
    for (k, d) in [0i16, 2, 4].into_iter().enumerate() {
        note(&mut e, 1 + k as u64, d);
    }
    let n = entry.desc.params.len();
    for i in 0..n {
        e.push_command(Command::SetParam {
            addr: ParamAddr {
                track: 0,
                slot: Slot::Modulator(0),
                param: i as u16,
            },
            norm: 0.8,
            at: Some((SR as f64 * (2.0 + 1.5 * i as f64)) as u64),
        });
    }
    let len = (SR as f64 * (3.5 + 1.5 * n as f64)) as usize;
    let (mut l, mut r) = (vec![0.0; len], vec![0.0; len]);
    for (a, b) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
        e.process(a, b);
    }
    std::fs::create_dir_all(dir)?;
    let p = dir.join("demo.wav");
    analysis::write_wav(&p, &l, &r, SR as u32).map_err(std::io::Error::other)?;
    Ok(Some(p))
}
