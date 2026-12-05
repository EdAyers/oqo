//! Effects through the whole app path: the delay locks to the tempo (measured from the
//! rendered audio), a modulator can aim at an effect's param from the 2D map, and the
//! module picker swaps modules live during a replay without losing or freeing anything.

use oqo::demo::{Builder, card_x};
use oqo::replay::{self, Options, Sent};
use oqo::session::Session;
use oqo::{Track, ui};
use oqo_engine::analysis::{onsets, stats, write_wav};
use oqo_engine::host_params::{ENV_SUSTAIN, HOST_PARAMS, TEMPO, mod_target};
use oqo_io::Key;
use oqo_module::{Command, Mods, NoteId, NoteMsg, ParamAddr, Slot};

#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const SR: u32 = 48_000;

fn saw() -> &'static oqo_module::ModuleEntry {
    &oqo::DEFAULT_MODULE
}

fn with_delay() -> Track {
    Track::new(saw()).with_fx([None, Some(&oqo_mod_delay::ENTRY), None])
}

fn set(slot: Slot, param: usize, plain: f32, d: &'static [oqo_module::ParamDesc]) -> Command {
    Command::SetParam {
        addr: ParamAddr {
            track: 0,
            slot,
            param: param as u16,
        },
        norm: d[param].to_norm(plain),
        at: Some(0),
    }
}

/// One short note through saw > delay at `bpm`, TIME on `beats`, mono sum of the output.
fn echo_run(bpm: f32, beats: f32, feedback: f32) -> Vec<f32> {
    let (mut e, _) = with_delay().engine(SR as f32).unwrap();
    let d = oqo_mod_delay::DESC.params;
    e.push_command(set(Slot::Host, TEMPO, bpm, &HOST_PARAMS));
    e.push_command(set(Slot::Host, ENV_SUSTAIN, 1.0, &HOST_PARAMS));
    e.push_command(set(
        Slot::Host,
        oqo_engine::host_params::ENV_RELEASE,
        0.02,
        &HOST_PARAMS,
    ));
    e.push_command(set(Slot::Space, oqo_mod_delay::p::TIME, beats, d));
    e.push_command(set(Slot::Space, oqo_mod_delay::p::FEEDBK, feedback, d));
    e.push_command(set(Slot::Space, oqo_mod_delay::p::MIX, 1.0, d));
    e.push_command(Command::Note {
        track: 0,
        msg: NoteMsg::On {
            id: NoteId(1),
            degree: 4,
            chroma: 0,
            velocity: 1.0,
            mods: Mods::default(),
        },
        at: Some(24_000),
    });
    e.push_command(Command::Note {
        track: 0,
        msg: NoteMsg::Off { id: NoteId(1) },
        at: Some(24_000 + 2400),
    });
    let n = SR as usize * 5;
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    for (a, b) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
        e.process(a, b);
    }
    l.iter().zip(&r).map(|(a, b)| 0.5 * (a + b)).collect()
}

#[test]
fn the_delay_tail_is_synced_to_the_tempo_measured_from_the_audio() {
    for (bpm, beats) in [(120.0f32, 1.0f32), (90.0, 1.0), (150.0, 0.75), (100.0, 0.5)] {
        let x = echo_run(bpm, beats, 0.55);
        let st = stats(&x);
        assert_eq!((st.nan, st.denormal), (0, 0));
        // each echo is a note-sized burst: find their starts
        let on = onsets(&x, SR, 0.004, 0.08);
        assert!(on.len() >= 4, "{bpm} bpm: onsets {on:?}");
        let want = (60.0 / bpm * beats * SR as f32) as f64;
        for w in on.windows(2).take(4) {
            let gap = (w[1] - w[0]) as f64;
            assert!(
                (gap - want).abs() < 0.004 * SR as f64,
                "{bpm} bpm, {beats} beats: echo gap {:.1} ms, want {:.1} ms",
                gap / SR as f64 * 1e3,
                want / SR as f64 * 1e3
            );
        }
        // and the tail decays: each echo quieter than the one before
        let peak = |a: usize| x[a..a + 3000].iter().fold(0.0f32, |m, v| m.max(v.abs()));
        let p: Vec<f32> = on.iter().take(4).map(|&a| peak(a)).collect();
        assert!(p[1] > p[2] && p[2] > p[3], "{p:?}");
        if (bpm, beats) == (120.0, 1.0) {
            let dir =
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scratch/effects");
            std::fs::create_dir_all(&dir).unwrap();
            write_wav(&dir.join("delay-120bpm.wav"), &x, &x, SR).unwrap();
        }
    }
}

#[test]
fn a_tempo_change_moves_the_echoes_with_it() {
    let at_120 = echo_run(120.0, 1.0, 0.5);
    let at_60 = echo_run(60.0, 1.0, 0.5);
    let gap = |x: &[f32]| {
        let on = onsets(x, SR, 0.004, 0.08);
        (on[1] - on[0]) as f64 / SR as f64
    };
    assert!((gap(&at_120) - 0.5).abs() < 0.004);
    assert!((gap(&at_60) - 1.0).abs() < 0.004);
}

fn key_ev(b: &mut Builder, ms: f64, k: Key) {
    b.tap(ms, k, 30.0);
}

#[test]
fn an_lfo_can_aim_at_the_delay_feedback_from_the_map_and_it_moves() {
    let t = with_delay().with_mods([Some(&oqo_mod_lfo::ENTRY), None, None]);
    let mut b = Builder::default();
    // 6 is SPACE, the delay's ECHO page
    key_ev(&mut b, 200.0, Key::Digit6);
    // hold 7, touch strip 1 (FEEDBK): LFO 1 aims at it
    b.key(400.0, Key::Digit7, true);
    b.drag(500.0, 100.0, &[(1, 0.35, 0.5)], &[(1, 0.35, 0.5)]);
    b.key(800.0, Key::Digit7, false);
    // keep the log going for 2.5 s
    b.key(2800.0, Key::Z, true);
    b.key(2900.0, Key::Z, false);
    b.evs.sort_by_key(|e| e.t().0);
    let rp = replay::run_track(
        &b.evs,
        &t,
        SR,
        &Options {
            chunk: 256,
            snap_every: Some(0.1),
        },
    );
    let s = &rp.session;
    let tg = s.target(0).expect("LFO 1 is aimed");
    assert_eq!((tg.module.as_str(), tg.name), ("DELAY", "FEEDBK"));
    assert_eq!(tg.slot, Slot::Space);
    // the 2D map has a DELAY column with its four params
    let cols = s.picker_columns(0);
    let delay = cols
        .iter()
        .find(|c| c.label == "DELAY")
        .expect("DELAY column");
    assert_eq!(delay.entries.len(), 4);
    // the effective feedback (what the DSP got) moves around its base while the LFO runs
    let fb: Vec<f32> = rp
        .snaps
        .iter()
        .filter(|s| s.secs > 1.0)
        .map(|s| s.snapshot.fx[1].params[oqo_mod_delay::p::FEEDBK])
        .collect();
    let (lo, hi) = fb
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
    assert!(
        hi - lo > 0.2,
        "feedback range {lo:.2}..{hi:.2} over {} snaps",
        fb.len()
    );
    // the base value stays where it was, as on the strip
    let d = &oqo_mod_delay::DESC.params[oqo_mod_delay::p::FEEDBK];
    assert!((s.base(Slot::Space, oqo_mod_delay::p::FEEDBK as u16) - d.default_norm()).abs() < 1e-5);
}

#[test]
fn the_picker_swaps_modules_live_and_everything_comes_back_to_be_freed_off_the_audio_thread() {
    let t = Track::new(saw()).with_mods([Some(&oqo_mod_lfo::ENTRY), None, None]);
    let mut b = Builder::default();
    b.key(100.0, Key::Z, true); // a held note through all of it
    // pick(ms, press the slot's key n times, card): rest on a card of the picker, lift
    let pick =
        |b: &mut Builder, ms: f64, key: Key, presses: usize, (slot, id): (Slot, Option<&str>)| {
            let x = card_x(slot, id);
            for i in 0..presses {
                key_ev(b, ms + 80.0 * i as f64, key);
            }
            b.path(
                ms + 80.0 * presses as f64,
                1,
                &[(0.0, x, 0.5), (150.0, x, 0.5)],
            );
        };
    pick(&mut b, 300.0, Key::Digit5, 2, (Slot::Colour, Some("drive"))); // COLOUR (empty): drive in
    pick(&mut b, 900.0, Key::Digit5, 1, (Slot::Colour, None)); // drive -> empty
    pick(
        &mut b,
        1300.0,
        Key::Digit5,
        2,
        (Slot::Colour, Some("drive")),
    ); // drive again (empty page: press, press)
    pick(&mut b, 1800.0, Key::Digit6, 2, (Slot::Space, Some("delay"))); // SPACE: delay in
    b.key(2300.0, Key::LeftShift, true);
    pick(&mut b, 2320.0, Key::Digit0, 2, (Slot::Master, Some("glue"))); // shift+0: GLUE in
    b.key(2750.0, Key::LeftShift, false);
    pick(
        &mut b,
        2800.0,
        Key::Digit3,
        2,
        (Slot::Instrument, Some("fm")),
    ); // the instrument (it is on page 3 only after a trip): saw -> fm
    pick(
        &mut b,
        3300.0,
        Key::Digit3,
        1,
        (Slot::Instrument, Some("saw")),
    ); // fm -> saw
    b.key(4000.0, Key::Z, false);
    b.evs.sort_by_key(|e| e.t().0);
    let run = || {
        replay::run_track(
            &b.evs,
            &t,
            SR,
            &Options {
                chunk: 256,
                snap_every: Some(0.5),
            },
        )
    };
    let rp = run();
    let swaps: Vec<_> = rp
        .sent
        .iter()
        .filter_map(|(_, s)| match s {
            Sent::Swap(slot, id) => Some((*slot, *id)),
            _ => None,
        })
        .collect();
    let clears = rp
        .sent
        .iter()
        .filter(|(_, s)| matches!(s, Sent::Clear(_)))
        .count();
    assert_eq!(
        swaps[..4],
        [
            (Slot::Colour, "drive"),
            (Slot::Colour, "drive"),
            (Slot::Space, "delay"),
            (Slot::Master, "glue"),
        ]
    );
    assert_eq!(swaps[4], (Slot::Instrument, "fm"));
    assert_eq!(swaps[5], (Slot::Instrument, "saw"));
    assert_eq!(swaps.len(), 6);
    assert_eq!(clears, 1, "drive went back to empty once");
    // the engine handed back one module per module that left: drive (cleared), the saw (swapped
    // for the fm), the fm, and the instrument swapped last
    let instrument_swaps = swaps.iter().filter(|(s, _)| *s == Slot::Instrument).count();
    assert_eq!(rp.retired, 1 + instrument_swaps, "{swaps:?}");
    assert_eq!(rp.dropped, (0, 0), "nothing rejected");
    // the audio is sane all the way
    let st = stats(&rp.left);
    assert_eq!((st.nan, st.denormal), (0, 0));
    assert!(st.peak < 1.0 && st.rms > 0.01, "{st:?}");
    // the session's picture matches what was sent
    let s = &rp.session;
    assert_eq!(s.fx[0].map(|d| d.id), Some("drive"));
    assert_eq!(s.fx[1].map(|d| d.id), Some("delay"));
    assert_eq!(s.fx[2].map(|d| d.id), Some("glue"));
    // deterministic: a second run is bit-identical
    let rp2 = run();
    assert!(
        rp.left == rp2.left && rp.right == rp2.right,
        "replays differ"
    );
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scratch/effects");
    std::fs::create_dir_all(&dir).unwrap();
    write_wav(&dir.join("swaps.wav"), &rp.left, &rp.right, SR).unwrap();
    // the screen through the swaps (the empty slot's page, then filled ones)
    if let Some(files) =
        oqo::frames::render_track_frames(&rp.snaps, &t, &dir.join("swap-frames"), (1280, 720))
            .unwrap()
    {
        assert!(files.len() >= 6);
    }
}

#[test]
fn emptying_a_slot_a_modulator_aimed_at_leaves_it_off_in_the_session_and_in_the_engine() {
    let t = with_delay().with_mods([Some(&oqo_mod_lfo::ENTRY), None, None]);
    let mut b = Builder::default();
    key_ev(&mut b, 200.0, Key::Digit6); // SPACE
    b.key(400.0, Key::Digit7, true);
    b.drag(500.0, 100.0, &[(1, 0.35, 0.5)], &[(1, 0.35, 0.5)]);
    b.key(800.0, Key::Digit7, false);
    // ROUTING is where the shortcut lands: go back to the delay's page and empty the slot
    key_ev(&mut b, 1100.0, Key::Digit6); // SPACE
    key_ev(&mut b, 1300.0, Key::Digit6); // the key again: the module picker
    let x = card_x(Slot::Space, None);
    b.path(1400.0, 2, &[(0.0, x, 0.5), (150.0, x, 0.5)]); // rest on EMPTY, lift
    b.key(2000.0, Key::Z, true);
    b.key(2100.0, Key::Z, false);
    b.evs.sort_by_key(|e| e.t().0);
    let rp = replay::run_track(
        &b.evs,
        &t,
        SR,
        &Options {
            chunk: 256,
            snap_every: Some(0.25),
        },
    );
    let s = &rp.session;
    assert!(s.fx[1].is_none());
    assert_eq!(s.choice(0), 0, "the target went OFF with its param");
    let last = rp.snaps.last().unwrap();
    let engine_choice = last.snapshot.host_params[mod_target(0)];
    assert_eq!(engine_choice, 0.0, "the engine agrees");
    // and the picker map no longer lists a DELAY column
    assert!(s.picker_columns(0).iter().all(|c| c.label != "DELAY"));
}

#[test]
fn the_effect_pages_render_and_the_frames_are_looked_at() {
    // saw > drive > delay, glue on the master; screenshots for a human/agent to look at
    let t = Track::new(saw())
        .with_fx([
            Some(&oqo_mod_drive::ENTRY),
            Some(&oqo_mod_delay::ENTRY),
            Some(&oqo_mod_glue::ENTRY),
        ])
        .with_mods([Some(&oqo_mod_lfo::ENTRY), None, None]);
    let mut b = Builder::default();
    b.key(100.0, Key::Z, true);
    b.key(150.0, Key::H, true);
    // 5: the colour slot's page (the instrument's page count does not matter), then 6 ECHO
    // and shift+0 GLUE
    key_ev(&mut b, 400.0, Key::Digit5);
    // DRIVE: push the strip
    b.drag(800.0, 200.0, &[(1, 0.1, 0.3)], &[(1, 0.1, 0.8)]);
    key_ev(&mut b, 1200.0, Key::Digit6); // ECHO
    b.drag(1400.0, 200.0, &[(1, 0.35, 0.3)], &[(1, 0.35, 0.7)]);
    b.key(1750.0, Key::LeftShift, true);
    key_ev(&mut b, 1800.0, Key::Digit0); // GLUE
    b.key(1850.0, Key::LeftShift, false);
    b.drag(2000.0, 200.0, &[(1, 0.1, 0.9)], &[(1, 0.1, 0.5)]);
    b.key(2800.0, Key::Z, false);
    b.key(2800.0, Key::H, false);
    b.evs.sort_by_key(|e| e.t().0);
    let rp = replay::run_track(
        &b.evs,
        &t,
        SR,
        &Options {
            chunk: 256,
            snap_every: Some(0.25),
        },
    );
    let st = stats(&rp.left);
    assert_eq!((st.nan, st.denormal), (0, 0));
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scratch/effects/frames");
    match oqo::frames::render_track_frames(&rp.snaps, &t, &dir, (1280, 720)).unwrap() {
        Some(files) => assert!(files.len() > 8),
        None => eprintln!("no GPU adapter: no frames"),
    }
    // every effect page puts something on the stage
    let mut views = t.views();
    let hud = ui::Hud { lines: vec![] };
    let mut seen = std::collections::BTreeSet::new();
    let mut prev = 0.0;
    for snap in &rp.snaps {
        let scene = ui::build_views(
            &snap.session,
            &snap.snapshot,
            &mut views,
            snap.secs,
            (snap.secs - prev) as f32,
            &hud,
        );
        prev = snap.secs;
        let (x0, y0, w, h) = ui::STAGE;
        let ink = (y0..y0 + h)
            .flat_map(|y| (x0..x0 + w).map(move |x| (x, y)))
            .filter(|&(x, y)| scene.cells[y * oqo_gfx::scene::COLS + x].dots != 0)
            .count();
        if matches!(
            snap.session.page().slot,
            Slot::Colour | Slot::Space | Slot::Master
        ) {
            assert!(ink > 20, "{} stage ink {ink}", snap.session.page().title);
            seen.insert(snap.session.page().title);
        }
    }
    assert_eq!(seen.len(), 3, "{seen:?}");
    let _ = Session::new(saw().desc);
}

/// A chord through the saw with one effect at its defaults: loudness against the dry chord.
fn chord_rms(fx: [Option<&'static oqo_module::ModuleEntry>; 3]) -> (f32, f32) {
    let (mut e, _) = Track::new(saw()).with_fx(fx).engine(SR as f32).unwrap();
    e.push_command(set(Slot::Host, ENV_SUSTAIN, 1.0, &HOST_PARAMS));
    for (k, d) in [0i16, 2, 4].into_iter().enumerate() {
        e.push_command(Command::Note {
            track: 0,
            msg: NoteMsg::On {
                id: NoteId(1 + k as u64),
                degree: d,
                chroma: 0,
                velocity: 1.0,
                mods: Mods::default(),
            },
            at: Some(0),
        });
    }
    let n = SR as usize * 2;
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    for (a, b) in l.chunks_mut(256).zip(r.chunks_mut(256)) {
        e.process(a, b);
    }
    let w = &l[SR as usize..];
    (
        analysis_rms(w),
        w.iter().fold(0.0f32, |m, v| m.max(v.abs())),
    )
}

fn analysis_rms(x: &[f32]) -> f32 {
    oqo_engine::analysis::rms(x)
}

#[test]
fn effects_at_their_defaults_keep_the_level_in_the_same_league_as_the_dry_chord() {
    let dry = chord_rms([None; 3]);
    for (name, fx) in [
        ("drive", [Some(&oqo_mod_drive::ENTRY), None, None]),
        ("delay", [None, Some(&oqo_mod_delay::ENTRY), None]),
        ("glue", [None, None, Some(&oqo_mod_glue::ENTRY)]),
    ] {
        let (rms, peak) = chord_rms(fx);
        let db = 20.0 * (rms / dry.0).log10();
        eprintln!(
            "{name}: rms {rms:.3} ({db:+.1} dB vs dry {:.3}), peak {peak:.3} (dry {:.3})",
            dry.0, dry.1
        );
        assert!(
            db.abs() < 9.0,
            "{name} changes the level by {db:+.1} dB at defaults"
        );
        assert!(peak < 1.0, "{name} peaks at {peak}");
    }
}
