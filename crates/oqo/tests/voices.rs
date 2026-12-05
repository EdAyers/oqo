//! ENV page and its shift layer SETTINGS, driven by a synthetic session through the
//! very same session + engine path as live: keys, shift, strip drags, page turns.
//! Frames land in `scratch/voices-frames/<module>/` for a human to look at.

use oqo::demo::Builder;
use oqo::replay::{self, Options, Sent};
use oqo::{frames, session::Session};
use oqo_engine::host_params::{BEND, GLIDE, MODE, MODE_LEGATO, VOICES};
use oqo_io::{InputEvent, Key};
use oqo_module::{ModuleEntry, Slot};
use std::path::Path;

#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

fn session_events() -> Vec<InputEvent> {
    let mut b = Builder::default();
    b.tap(0.0, Key::Right, 40.0); // FILTER -> OSC (saw) / the only page (fm)
    b.tap(100.0, Key::Right, 40.0); // -> ENV (saw)
    b.tap(200.0, Key::Right, 40.0); // saw: back to FILTER; fm: ENV
    b.tap(300.0, Key::Right, 40.0); // saw: OSC; fm: back to its page
    b.tap(400.0, Key::Right, 40.0); // saw: ENV
    b.key(500.0, Key::Z, true);
    b.key(520.0, Key::D, true);
    b.key(540.0, Key::C, true);
    b.drag(700.0, 300.0, &[(1, 0.35, 0.1)], &[(1, 0.35, 0.5)]); // DECAY on ENV
    b.key(1100.0, Key::LeftShift, true); // SETTINGS while held
    b.drag(1200.0, 300.0, &[(2, 0.1, 0.5)], &[(2, 0.1, 0.92)]); // MODE -> LEGATO
    b.drag(1600.0, 300.0, &[(3, 0.35, 0.1)], &[(3, 0.35, 0.6)]); // GLIDE
    b.drag(2000.0, 300.0, &[(4, 0.6, 0.5)], &[(4, 0.6, 0.3)]); // VOICES
    b.key(2500.0, Key::LeftShift, false); // back to ENV
    b.key(2700.0, Key::Z, false);
    b.key(2720.0, Key::D, false);
    b.key(2740.0, Key::C, false);
    b.evs.sort_by_key(|e| e.t().0);
    b.evs
}

fn run(entry: &'static ModuleEntry) -> replay::Replay {
    replay::run(
        &session_events(),
        entry,
        48_000,
        &Options {
            chunk: 256,
            snap_every: Some(0.25),
        },
    )
}

fn host_sets(r: &replay::Replay, param: usize) -> Vec<f32> {
    r.sent
        .iter()
        .filter_map(|(_, s)| match s {
            Sent::Param(a, v) if a.slot == Slot::Host && a.param as usize == param => Some(*v),
            _ => None,
        })
        .collect()
}

#[test]
fn shift_turns_env_into_settings_and_strips_drive_the_host_params() {
    let r = run(&oqo_mod_saw::ENTRY);
    // page titles over time: ENV, SETTINGS while shift is down, ENV after
    let title = |secs: f64| {
        r.snaps
            .iter()
            .min_by(|a, b| (a.secs - secs).abs().total_cmp(&(b.secs - secs).abs()))
            .map(|s| s.session.page().title)
            .unwrap()
    };
    assert_eq!(title(0.75), "ENV");
    assert_eq!(title(1.5), "SETTINGS");
    assert_eq!(title(2.25), "SETTINGS");
    assert_eq!(title(2.75), "ENV");
    // MODE strip: absolute zones, dragged from the middle zone (MONO) up to LEGATO
    let mode = host_sets(&r, MODE);
    assert_eq!(mode.last(), Some(&1.0), "{mode:?}");
    assert_eq!((mode.last().unwrap() * 2.0).round() as usize, MODE_LEGATO);
    assert!(mode.contains(&0.5), "passed through MONO: {mode:?}");
    // GLIDE continuous, VOICES stepped to 3 (index 2 of 8)
    let glide = host_sets(&r, GLIDE);
    assert!(glide.len() > 3 && glide.windows(2).all(|w| w[1] >= w[0]));
    let voices = host_sets(&r, VOICES);
    assert_eq!(voices.last().map(|v| (v * 7.0).round() as usize), Some(2));
    assert!(host_sets(&r, BEND).is_empty(), "BEND untouched");
    // the ENV page param moved too, and the engine took all of it
    assert!(!host_sets(&r, 1).is_empty());
    let st = oqo_engine::analysis::stats(&r.left);
    assert_eq!((st.nan, st.denormal), (0, 0));
}

#[test]
fn settings_is_a_shift_layer_not_a_ring_page_and_shift_arrows_reach_it() {
    // ←/→ never lands on SETTINGS (the shift layer of ENV) or SONG (shift+→ twice)
    let s = Session::new(oqo_mod_saw::ENTRY.desc);
    assert_eq!(
        s.pages.iter().map(|p| p.title).collect::<Vec<_>>(),
        // (the empty effect slots are blank pages at the end, outside the ring)
        [
            "SOUND", "ENV", "SONG", "SETTINGS", "COLOUR", "SPACE", "GLUE"
        ]
    );
    assert_eq!(s.ring_len(), 2);
    // shift+→ jumps to the host pages from anywhere
    let mut s = s;
    let mut out = Vec::new();
    let key = |k: Key, down: bool| {
        InputEvent::Key(oqo_io::KeyEvent {
            t: oqo_io::Nanos(1),
            key: k,
            down,
        })
    };
    s.feed(&key(Key::LeftShift, true), &mut out);
    s.feed(&key(Key::Right, true), &mut out);
    assert_eq!(s.page().title, "SETTINGS");
    s.feed(&key(Key::LeftShift, false), &mut out);
    assert_eq!(s.page().title, "ENV");
}

fn frames_for(entry: &'static ModuleEntry) {
    let r = run(entry);
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .join("scratch/voices-frames")
        .join(entry.desc.id);
    let _ = std::fs::remove_dir_all(&dir);
    match frames::render_frames(&r.snaps, entry, &dir, (1280, 720)).unwrap() {
        Some(f) => assert_eq!(f.len(), r.snaps.len()),
        None => eprintln!("no GPU adapter: no frames"),
    }
}

#[test]
fn frames_saw() {
    frames_for(&oqo_mod_saw::ENTRY);
}

#[test]
fn frames_fm() {
    frames_for(
        oqo_modules::REGISTRY
            .iter()
            .find(|e| e.desc.id == "fm")
            .unwrap(),
    );
}
