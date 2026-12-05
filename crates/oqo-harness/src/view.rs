//! The view check: the module's stage must draw without panicking at any canvas
//! size, draw *something*, and react to telemetry/params. Renders the app's own
//! screen (`oqo::ui::build`) for a few states to PNGs a human/agent can look at.

use crate::rig::{self, Ev, Script};
use crate::{Check, Status, guarded};
use oqo::session::Session;
use oqo::ui::{self, Hud};
use oqo_engine::Snapshot;
use oqo_gfx::scene::{COLS, Scene};
use oqo_gfx::{Renderer, headless_device, write_png};
use oqo_module::*;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(crate) struct Rec {
    pub w: usize,
    pub h: usize,
    pub items: usize,
    pub bad_level: bool,
}

impl Canvas for Rec {
    fn size(&self) -> (usize, usize) {
        (self.w, self.h)
    }
    fn text(&mut self, _c: usize, _r: usize, _s: &str, level: f32) {
        self.items += 1;
        self.bad_level |= !level.is_finite();
    }
    fn dot(&mut self, _x: i32, _y: i32, level: f32) {
        self.items += 1;
        self.bad_level |= !level.is_finite();
    }
}

/// What each PNG captures, by file stem (`view-<name>.png`); printed in the report.
pub fn caption(file: &str) -> Option<&'static str> {
    let stem = file.strip_suffix(".png")?.strip_prefix("view-")?;
    STATES
        .iter()
        .find(|s| s.0 == stem)
        .map(|s| s.1)
        .or_else(|| crate::seq::caption(stem))
        .or_else(|| crate::modulator::caption(stem))
        .or_else(|| crate::effect::caption(stem))
}

/// (name, caption, notes (scale degrees), params all set to, seconds the notes are held (None = never released)).
type StateSpec = (
    &'static str,
    &'static str,
    &'static [i16],
    Option<f32>,
    Option<f32>,
);
const STATES: [StateSpec; 4] = [
    (
        "idle",
        "no notes, params at defaults: the view with silent voices",
        &[],
        None,
        None,
    ),
    (
        "one-note",
        "one voice held for 0.45 s, params at defaults: per-voice drawing for a single sounding voice",
        &[3],
        None,
        None,
    ),
    (
        "chord-params-high",
        "five voices held for 0.45 s, every param at 0.8: busy per-voice drawing and the params' extreme look",
        &[0, 2, 4, 7, 9],
        Some(0.8),
        None,
    ),
    (
        "chord-released",
        "the chord 0.15 s after note-off, voices in release (host env falling): released-voice drawing",
        &[0, 2, 4, 7, 9],
        None,
        Some(0.25),
    ),
];

struct State {
    name: &'static str,
    session: Session,
    snap: Snapshot,
}

fn states(entry: &'static ModuleEntry) -> Result<Vec<State>, String> {
    let d = entry.desc;
    let np = d.params.len();
    let mut out = Vec::new();
    for (name, _caption, notes, norm, release) in STATES {
        let mut s = Script::new(0.0);
        if let Some(n) = norm {
            for i in 0..np {
                s = s.at_frame(0, Ev::Param(i, n));
            }
        }
        for (k, &deg) in notes.iter().enumerate() {
            s = s.at(0.05, Ev::On(1 + k as u64, deg));
            if let Some(t) = release {
                s = s.at(t, Ev::Off(1 + k as u64));
            }
        }
        s.len = (if release.is_some() { 0.4 } else { 0.5 } * rig::SR) as usize;
        let p = rig::play(entry, &s, 64)?;
        let mut session = Session::new(d);
        if let Some(n) = norm {
            session.norm.iter_mut().for_each(|v| *v = n);
        }
        let snap = p
            .shared
            .snapshot(np, oqo_engine::host_params::HOST_PARAMS.len());
        out.push(State {
            name,
            session,
            snap,
        });
    }
    Ok(out)
}

pub(crate) fn stage_signature(scene: &Scene) -> (usize, Vec<(char, u8)>) {
    let (x0, y0, w, h) = ui::STAGE;
    let mut sig = Vec::new();
    let mut ink = 0;
    for y in y0..y0 + h {
        for x in x0..x0 + w {
            let c = scene.cells[y * COLS + x];
            let lit = c.dots != 0 || (c.ch != ' ' && c.ch != '\0' && c.glyph > 0.0);
            ink += lit as usize;
            sig.push((c.ch, c.dots));
        }
    }
    (ink, sig)
}

pub fn check(entry: &'static ModuleEntry, out_dir: Option<&Path>) -> (Check, Vec<PathBuf>) {
    let mut files = Vec::new();
    let c = guarded("view", || {
        let d = entry.desc;
        // robustness at awkward canvas sizes, with idle and busy telemetry
        let plain: Vec<f32> = d.params.iter().map(|p| p.default).collect();
        let mut busy_host = HostTelemetry::default();
        for (i, v) in busy_host.voices.iter_mut().take(4).enumerate() {
            *v = VoiceTel {
                active: true,
                pitch: 48.0 + 3.0 * i as f32,
                env: 0.7,
                released: false,
                stage: 1,
            };
        }
        let mut view = (entry.view)();
        for (w, h) in [(92, 9), (30, 4), (8, 3), (3, 1), (1, 1), (0, 0), (200, 60)] {
            for (label, host, words) in [
                ("idle", HostTelemetry::default(), 0.0f32),
                ("busy", busy_host, 0.5),
            ] {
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
                let r = catch_unwind(AssertUnwindSafe(|| view.draw(&ctx, &mut rec)));
                if r.is_err() {
                    return Check::fail(
                        "view",
                        format!("View::draw panicked on a {w}x{h} canvas ({label} telemetry)"),
                        "Guard small canvases (`if w < 8 || h < 3 { return }`), avoid unwrap, \
                         division by zero and `usize` subtraction that can underflow, and index \
                         telemetry/params only within their length.",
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

        let sts = match states(entry) {
            Ok(s) => s,
            Err(e) => return Check::fail("view", e, "The host could not start the module."),
        };
        let mut view = (entry.view)();
        let mut scenes = Vec::new();
        for st in &sts {
            let hud = Hud {
                lines: vec![format!("harness state: {}", st.name)],
            };
            let scene = catch_unwind(AssertUnwindSafe(|| {
                ui::build(&st.session, &st.snap, view.as_mut(), 0.5, 0.016, &hud)
            }));
            match scene {
                Ok(s) => scenes.push(s),
                Err(_) => {
                    return Check::fail(
                        "view",
                        format!("View::draw panicked in state {}", st.name),
                        "See the panic message above; the view runs on the UI thread, a panic kills the app.",
                    );
                }
            }
        }
        let sigs: Vec<_> = scenes.iter().map(stage_signature).collect();
        let inks: Vec<usize> = sigs.iter().map(|s| s.0).collect();
        if inks.iter().all(|&n| n == 0) {
            return Check::fail(
                "view",
                "the stage is empty in every state (idle, one note, chord, released chord)",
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
                    for (st, sc) in sts.iter().zip(&scenes) {
                        let rgba = r.render_to_rgba(sc, 0.5);
                        let p = dir.join(format!("view-{}.png", st.name));
                        if write_png(&p, w, h, &rgba).is_ok() {
                            files.push(p);
                        }
                    }
                }
                None => png_note = " (no GPU adapter: PNGs skipped)".into(),
            }
        }
        let same = sigs.windows(2).all(|w| w[0].1 == w[1].1);
        let summary = format!(
            "draws at 7 canvas sizes; stage cells lit idle/note/chord/released = {}/{}/{}/{}{png_note}",
            inks[0], inks[1], inks[2], inks[3]
        );
        if same {
            return Check {
                status: Status::Warn,
                fix: "The stage looks identical whether idle, playing one note, or a chord with \
                      other params: the view ignores telemetry and params. Draw from ctx.params, \
                      ctx.telemetry and ctx.host.voices so it moves with the sound."
                    .into(),
                ..Check::pass("view", summary)
            };
        }
        Check::pass("view", summary)
    });
    (c, files)
}
