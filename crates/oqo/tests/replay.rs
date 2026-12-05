//! Replay the checked-in fixture session headless (same session + engine code
//! as live) and assert on what it sounds like and shows.
//! Regenerate the fixture with `cargo run -p oqo -- synth crates/oqo/tests/fixtures/session.jsonl`.

use oqo::replay::{self, Options, Sent};
use oqo::session::{DEFAULT_SCALE, Session};
use oqo::{DEFAULT_MODULE, demo, frames};
use oqo_engine::Engine;
use oqo_engine::analysis::{onsets, stats};
use oqo_io::{InputEvent, Key};
use oqo_module::{Command, Mods, NoteMsg, ParamAddr, Slot};
use std::path::Path;

#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/session.jsonl");
const SR: u32 = 48_000;

fn events() -> Vec<InputEvent> {
    oqo::load_log(Path::new(FIXTURE)).unwrap()
}

fn run(chunk: usize, snap: Option<f64>) -> replay::Replay {
    replay::run(
        &events(),
        &DEFAULT_MODULE,
        SR,
        &Options {
            chunk,
            snap_every: snap,
        },
    )
}

#[test]
fn fixture_matches_generator() {
    let text = std::fs::read(FIXTURE).unwrap();
    assert!(
        text == demo::to_jsonl(&demo::events()),
        "fixture is stale: regenerate with `cargo run -p oqo -- synth {FIXTURE}`"
    );
}

#[test]
fn audio_is_clean_and_independent_of_callback_size() {
    let a = run(256, None);
    let st = stats(&a.left);
    assert_eq!((st.nan, st.denormal), (0, 0));
    assert!(st.peak > 0.05 && st.peak < 0.95, "peak {}", st.peak);
    assert_eq!(a.left, a.right, "mono source: both channels equal");
    let secs = a.left.len() as f64 / SR as f64;
    assert!((10.5..11.0).contains(&secs), "{secs}");
    for chunk in [1, 64, 1000, 4096] {
        let b = run(chunk, None);
        assert!(
            a.left == b.left,
            "output differs with callback size {chunk}"
        );
    }
    assert_eq!(a.dropped, (0, 0));
}

fn note_ons(rp: &replay::Replay) -> Vec<(u64, i16, Mods)> {
    rp.sent
        .iter()
        .filter_map(|(s, m)| match m {
            Sent::Note(NoteMsg::On { degree, mods, .. }) => Some((*s, *degree, *mods)),
            _ => None,
        })
        .collect()
}

#[test]
fn notes_land_on_the_key_times_with_the_right_degrees() {
    let rp = run(256, None);
    let ons = note_ons(&rp);
    // Z A Q | Z D C | E | S | ctrl+K | Z  on the three-row fourths grid (row up = +3)
    let want = [
        (Key::Z, 0),
        (Key::A, 3),
        (Key::Q, 6),
        (Key::Z, 0),
        (Key::D, 5),
        (Key::C, 2),
        (Key::E, 8),
        (Key::S, 4),
        (Key::K, 10),
        (Key::Z, 0),
    ];
    assert_eq!(
        ons.iter().map(|o| o.1).collect::<Vec<_>>(),
        want.iter().map(|w| w.1).collect::<Vec<_>>()
    );
    let downs: Vec<_> = events()
        .iter()
        .filter_map(|e| match e {
            InputEvent::Key(k) if k.down && want.iter().any(|w| w.0 == k.key) => {
                Some(replay::sample_of(k.t.0, rp.t0, SR))
            }
            _ => None,
        })
        .collect();
    assert_eq!(ons.iter().map(|o| o.0).collect::<Vec<_>>(), downs);
    // only the ctrl+K note carries a modifier
    assert!(ons.iter().all(|o| o.2.has(Mods::CTRL) == (o.1 == 10)));
    // and the sound starts there: first audible sample within the 2 ms attack
    for (i, on) in onsets(&rp.left, SR, 0.003, 0.05).iter().enumerate() {
        let want_ms = [0.0, 500.0, 1000.0, 1500.0, 4300.0, 7000.0, 8551.0, 9400.0][i];
        let ms = *on as f64 * 1000.0 / SR as f64;
        assert!(
            (ms - want_ms).abs() < 3.0,
            "onset {i} at {ms} ms, key at {want_ms}"
        );
    }
    // exact silence right up to the E key at 4.3 s, and sound from its very sample
    let s = ons[6].0 as usize;
    assert!(rp.left[s - 2000..s].iter().all(|&v| v == 0.0));
    // (a polyBLEP saw is exactly 0 at phase 0, so the first nonzero sample is s or s+1)
    let first = rp.left[s..].iter().position(|&v| v != 0.0).unwrap();
    assert!(
        first <= 2,
        "first audible sample is {first} after the key's sample"
    );
    // the note is the pitch the scale says: degree 8 of C minor from C3 = D4 (62).
    // The sub oscillator is an octave down, so the waveform repeats at half that.
    let hz = oqo_engine::analysis::pitch_hz(&rp.left[s + 480..s + 4300], SR, 120.0, 200.0);
    let want = 440.0 * ((62.0f32 - 69.0) / 12.0).exp2() / 2.0;
    assert!((hz - want).abs() / want < 0.03, "{hz} vs {want}");
    assert_eq!(DEFAULT_SCALE.resolve(8, 0), 62.0);
}

fn last_param(rp: &replay::Replay, slot: Slot, param: u16, before_s: f64) -> Option<f32> {
    rp.sent
        .iter()
        .filter(|(s, _)| (*s as f64) < before_s * SR as f64)
        .filter_map(|(_, m)| match m {
            Sent::Param(
                ParamAddr {
                    slot: sl, param: p, ..
                },
                v,
            ) if *sl == slot && *p == param => Some(*v),
            _ => None,
        })
        .next_back()
}

#[test]
fn params_follow_the_touches_on_every_page() {
    let rp = run(256, None);
    let strip = |y: f32| (y - 0.06) / 0.88;
    let near = |a: Option<f32>, b: f32| {
        let a = a.expect("param was set");
        assert!((a - b).abs() < 1e-3, "{a} vs {b}");
    };
    // FILTER page: strip 1 drag to y 0.9 -> CUTOFF; strip 2 to y 0.7 -> RES
    near(last_param(&rp, Slot::Instrument, 0, 4.0), strip(0.9));
    near(last_param(&rp, Slot::Instrument, 1, 4.0), strip(0.7));
    // same page: DETUNE (strip 4, y 0.9), SWEEP (strip 3, y 0.8)
    near(last_param(&rp, Slot::Instrument, 3, 6.0), strip(0.9));
    near(last_param(&rp, Slot::Instrument, 2, 6.0), strip(0.8));
    // ENV page (host params): DECAY (strip 2, y 0.6), RELEASE (strip 4, y 0.7)
    near(last_param(&rp, Slot::Host, 1, 7.5), strip(0.6));
    near(last_param(&rp, Slot::Host, 3, 7.5), strip(0.7));
    // untouched params were never sent
    assert!(last_param(&rp, Slot::Instrument, 3, 4.0).is_none());
    assert!(last_param(&rp, Slot::Instrument, 2, 4.0).is_none());
}

#[test]
fn esc_releases_the_trackpad_and_drags_do_nothing_until_grabbed() {
    let rp = run(256, Some(0.5));
    let in_window = |a: f64, b: f64| {
        rp.sent
            .iter()
            .filter(|(s, m)| {
                (a * SR as f64..b * SR as f64).contains(&(*s as f64))
                    && matches!(m, Sent::Param(..))
            })
            .count()
    };
    assert!(in_window(7.0, 7.7) > 0, "drags before Esc move params");
    assert_eq!(in_window(7.85, 8.35), 0, "released: the drag is ignored");
    assert!(in_window(9.9, 11.0) > 0, "backspace after re-grab resets");
    let at = |s: f64| rp.snaps.iter().find(|x| x.secs >= s).unwrap();
    assert!(at(7.5).session.captured && !at(8.0).session.captured && at(9.0).session.captured);
}

#[test]
fn pages_turn_and_backspace_resets_only_the_current_page() {
    let rp = run(256, Some(0.5));
    let page = |s: f64| {
        rp.snaps
            .iter()
            .find(|x| x.secs >= s)
            .unwrap()
            .session
            .page()
            .title
    };
    assert_eq!(
        [page(1.0), page(5.0), page(7.0), page(9.5)],
        ["SOUND", "SOUND", "ENV", "SOUND"]
    );
    let d = DEFAULT_MODULE.desc;
    let fin = &rp.session;
    // the SOUND page (the one dragged on, twice) is reset to defaults; the ENV page keeps
    // what was dragged
    for i in 0..4 {
        assert!(
            (fin.norm[i] - d.params[i].default_norm()).abs() < 1e-6,
            "param {i}"
        );
    }
    for i in [1, 3] {
        assert!(
            (fin.host_norm[i] - oqo_engine::host_params::HOST_PARAMS[i].default_norm()).abs()
                > 0.05
        );
    }
}

#[test]
fn reserved_keys_do_nothing() {
    let mut s = Session::new(DEFAULT_MODULE.desc);
    let mut out = Vec::new();
    for k in [Key::F13, Key::CapsLock] {
        s.feed(
            &InputEvent::Key(oqo_io::KeyEvent {
                t: oqo_io::Nanos(1),
                key: k,
                down: true,
            }),
            &mut out,
        );
    }
    assert!(out.is_empty() && s.held.is_empty() && s.n_keys == 0);
}

#[test]
fn cmd_q_quits_and_cmd_keys_never_play() {
    let mut s = Session::new(DEFAULT_MODULE.desc);
    let mut out = Vec::new();
    let key = |s: &mut Session, k: Key, down: bool, out: &mut Vec<Command>| {
        s.feed(
            &InputEvent::Key(oqo_io::KeyEvent {
                t: oqo_io::Nanos(1),
                key: k,
                down,
            }),
            out,
        )
    };
    key(&mut s, Key::A, true, &mut out); // a held note
    key(&mut s, Key::LeftCommand, true, &mut out); // cmd releases it (macOS eats key-ups under cmd)
    assert!(matches!(
        out.last(),
        Some(Command::Note {
            msg: NoteMsg::Off { .. },
            ..
        })
    ));
    let n = out.len();
    key(&mut s, Key::S, true, &mut out); // cmd+S: not a note
    assert_eq!(out.len(), n);
    assert!(!s.quit);
    key(&mut s, Key::Q, true, &mut out);
    assert!(s.quit);
}

#[test]
fn engine_and_commands_do_not_allocate_over_the_whole_session() {
    // build every command up front (the control side may allocate) ...
    let rp = run(256, None);
    let mut s = Session::new(DEFAULT_MODULE.desc);
    let t0 = events()[0].t().0;
    let mut timed: Vec<Command> = s.start();
    for c in &mut timed {
        c.set_at(Some(0));
    }
    let mut out = Vec::new();
    for ev in events() {
        out.clear();
        s.feed(&ev, &mut out);
        let at = replay::sample_of(ev.t().0, t0, SR);
        for mut c in out.drain(..) {
            c.set_at(Some(at));
            timed.push(c);
        }
    }
    let (mut engine, _) = Engine::new(SR as f32, 1, &DEFAULT_MODULE).unwrap();
    let (mut l, mut r) = (vec![0.0f32; rp.left.len()], vec![0.0f32; rp.left.len()]);
    // ... and the audio side must not. Commands are fed as time passes, like live
    // (the engine's queue is bounded).
    let mut it = timed.into_iter().peekable();
    assert_no_alloc::assert_no_alloc(|| {
        for (k, (a, b)) in l.chunks_mut(64).zip(r.chunks_mut(64)).enumerate() {
            let end = (k as u64 + 1) * 64;
            while it.peek().is_some_and(|c| cmd_at(c) < end) {
                engine.push_command(it.next().unwrap());
            }
            engine.process(a, b);
        }
        std::mem::forget(it); // dropping the (emptied) Vec iterator would free its buffer
    });
    assert!(l.iter().any(|v| v.abs() > 0.05));
    assert!(l == rp.left, "same audio as the replay path");
}

fn cmd_at(c: &Command) -> u64 {
    match c {
        Command::SetParam { at, .. } | Command::Note { at, .. } | Command::Action { at, .. } => {
            at.unwrap_or(0)
        }
        _ => 0,
    }
}

#[test]
fn png_frames_render_and_show_the_strips_move() {
    let rp = run(4096, Some(0.5));
    let dir = std::env::temp_dir().join(format!("oqo-frames-{}", std::process::id()));
    let Some(frames) = frames::render_frames(&rp.snaps, &DEFAULT_MODULE, &dir, (960, 540)).unwrap()
    else {
        eprintln!("no GPU adapter: skipping");
        return;
    };
    assert_eq!(frames.len(), rp.snaps.len());
    let lit = |p: &Path, x: (usize, usize), y: (usize, usize)| -> u64 {
        let d = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(p).unwrap()));
        let mut r = d.read_info().unwrap();
        let mut buf = vec![0; r.output_buffer_size()];
        let info = r.next_frame(&mut buf).unwrap();
        let w = info.width as usize;
        let mut sum = 0u64;
        for yy in y.0..y.1 {
            for xx in x.0..x.1 {
                sum += buf[(yy * w + xx) * 4] as u64; // red channel (orange identity)
            }
        }
        sum
    };
    let at = |s: f64| {
        &frames
            .iter()
            .min_by_key(|f| ((f.1 - s).abs() * 1000.0) as u64)
            .unwrap()
            .0
    };
    // strip 1 region (CUTOFF), 960x540: x 30..240, y 270..415. Cutoff is 0.55 at the start, ~0.95 at 3 s.
    let before = lit(at(0.0), (30, 240), (270, 415));
    let after = lit(at(3.0), (30, 240), (270, 415));
    assert!(after > before * 13 / 10, "strip fill {before} -> {after}");
    // trackpad released: whole screen switches colour identity (red drops, no orange)
    assert_ne!(
        std::fs::read(at(7.5)).unwrap(),
        std::fs::read(at(8.0)).unwrap()
    );
    let _ = std::fs::remove_dir_all(&dir);
}
