//! The modulation surface: the hold-7/8/9 shortcut, ROUTING on shift, the 2D target
//! picker and its list variant, all as a pure function of the input log.

use oqo::demo::Builder;
use oqo::session::{PickerMode, Session, is_routing};
use oqo::{Track, demo};
use oqo_engine::host_params::{HOST_PARAMS, mod_depth, mod_target};
use oqo_io::{InputEvent, Key};
use oqo_module::{Command, Slot};

#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

fn track() -> Track {
    let lfo = &oqo_mod_lfo::ENTRY;
    Track::new(&oqo::DEFAULT_MODULE).with_mods([Some(lfo), Some(lfo), Some(lfo)])
}

fn feed(s: &mut Session, evs: &[InputEvent]) -> Vec<Command> {
    let mut out = Vec::new();
    for e in evs {
        s.feed(e, &mut out);
    }
    out
}

fn sets(out: &[Command], slot: Slot, param: usize) -> Vec<f32> {
    out.iter()
        .filter_map(|c| match c {
            Command::SetParam { addr, norm, .. }
                if addr.slot == slot && addr.param as usize == param =>
            {
                Some(*norm)
            }
            _ => None,
        })
        .collect()
}

fn titles(s: &Session) -> Vec<&'static str> {
    s.pages.iter().map(|p| p.title).collect()
}

/// Hold `digit`, touch strip `x` of the current page (a finger that stays still), lift.
fn assign(b: &mut Builder, ms: f64, digit: Key, x: f32, id: u32) {
    b.key(ms, digit, true);
    b.drag(ms + 50.0, 100.0, &[(id, x, 0.5)], &[(id, x, 0.5)]);
    b.key(ms + 250.0, digit, false);
}

#[test]
fn holding_a_number_and_touching_a_strip_aims_that_modulator_and_lands_on_routing() {
    let mut s = track().session();
    assert!(
        !titles(&s).contains(&"WAVE"),
        "no modulator pages until one is aimed"
    );
    let mut b = Builder::default();
    assign(&mut b, 0.0, Key::Digit8, 0.35, 1); // strip 1 of FILTER = RES
    b.evs.sort_by_key(|e| e.t().0);
    let out = feed(&mut s, &b.evs);
    // RES is the saw's second param, so choice 2; the table has the saw's params first
    assert_eq!(s.choice(1), 2);
    assert_eq!(s.target(1).map(|t| t.name), Some("RES"));
    assert_eq!(s.choice(0), 0, "the other modulators are untouched");
    // the TARGET param went out, and a depth so the modulator is not silent
    let target = sets(&out, Slot::Host, mod_target(1));
    assert_eq!(target, vec![2.0 / 63.0]);
    assert_eq!(s.depth(1), 0.25);
    // the finger only pointed: RES itself was not set by it
    assert!(sets(&out, Slot::Instrument, 1).is_empty());
    assert_eq!(s.norm[1], oqo_mod_saw::DESC.params[1].default_norm());
    // pages: ~2's pages exist after the play pages, and the screen is on its ROUTING
    assert_eq!(
        titles(&s),
        [
            "SOUND", "ENV", "SHAPE", "PLAY", "WAVE", "SONG", "SETTINGS", "ROUTING", "COLOUR",
            "SPACE", "GLUE"
        ]
    );
    assert_eq!(is_routing(&s.pages[s.page]), Some(1));
    assert_eq!(s.pages[s.page].slot, Slot::Host);
    // modulator pages are in the ring, ROUTING is not
    assert_eq!(s.ring(), [0, 1, 4]);
    assert_eq!(s.pages[4].slot, Slot::Modulator(1));
}

#[test]
fn shift_on_a_modulator_page_shows_its_routing_and_arrows_leave_routing() {
    let mut s = track().session();
    let mut b = Builder::default();
    assign(&mut b, 0.0, Key::Digit7, 0.1, 1);
    let mut out = feed(&mut s, &{
        b.evs.sort_by_key(|e| e.t().0);
        b.evs
    });
    let press = |s: &mut Session, out: &mut Vec<Command>, k: Key| {
        s.feed(&demo_key(k, true), out);
        s.feed(&demo_key(k, false), out);
    };
    // on ROUTING; Right goes to the modulator's first page, not round the ring
    assert_eq!(s.page().title, "ROUTING");
    press(&mut s, &mut out, Key::Right);
    assert_eq!(
        (s.page().title, s.page().slot),
        ("WAVE", Slot::Modulator(0))
    );
    // holding shift turns it into ROUTING (TARGET, DEPTH), like SETTINGS on ENV
    s.feed(&demo_key(Key::LeftShift, true), &mut out);
    assert_eq!(s.page().title, "ROUTING");
    assert_eq!(s.page().params, [mod_target(0) as u8, mod_depth(0) as u8]);
    s.feed(&demo_key(Key::LeftShift, false), &mut out);
    assert_eq!(s.page().title, "WAVE");
}

fn demo_key(k: Key, down: bool) -> InputEvent {
    let mut b = Builder::default();
    b.key(0.0, k, down);
    b.evs.remove(0)
}

#[test]
fn a_strip_that_cannot_be_modulated_ignores_the_shortcut() {
    // go to the ENV page then OSC... SONG's strips are not targets; so is anything stepped.
    // The LFO's SHAPE (stepped) on its own page: modulators are only reachable once on, so
    // use the saw's page after the shortcut put modulator 1 on, aiming modulator 2 at it.
    let mut s = track().session();
    let mut b = Builder::default();
    assign(&mut b, 0.0, Key::Digit7, 0.1, 1);
    let mut out = feed(&mut s, &{
        b.evs.sort_by_key(|e| e.t().0);
        b.evs
    });
    s.feed(&demo_key(Key::Right, true), &mut out); // ~1 WAVE: RATE SHAPE SKEW PHASE
    s.feed(&demo_key(Key::Right, false), &mut out);
    out.clear();
    let mut b = Builder::default();
    assign(&mut b, 1000.0, Key::Digit8, 0.35, 2); // strip 2 = SHAPE: stepped
    assert_eq!(
        feed(&mut s, &{
            b.evs.sort_by_key(|e| e.t().0);
            b.evs
        })
        .iter()
        .filter(|c| matches!(c, Command::SetParam { .. }))
        .count(),
        0,
        "stepped params are not targets"
    );
    assert_eq!(s.choice(1), 0);
    assert_eq!(s.page().title, "WAVE", "and the page does not move");
    // but modulator 2 may aim at modulator 1's RATE (a lower slot): the cheap acyclic rule
    let mut b = Builder::default();
    assign(&mut b, 2000.0, Key::Digit8, 0.1, 3);
    feed(&mut s, &{
        b.evs.sort_by_key(|e| e.t().0);
        b.evs
    });
    assert_eq!(
        s.target(1).map(|t| (t.module.as_str(), t.name)),
        Some(("~1", "RATE"))
    );
    // while modulator 1 cannot aim at modulator 2 (or itself)
    let mut b = Builder::default();
    s.feed(&demo_key(Key::Right, true), &mut Vec::new());
    s.feed(&demo_key(Key::Right, false), &mut Vec::new());
    assign(&mut b, 3000.0, Key::Digit7, 0.1, 4); // ~1 PHASE page: PHASE
    feed(&mut s, &{
        b.evs.sort_by_key(|e| e.t().0);
        b.evs
    });
    assert_eq!(s.target(0).map(|t| t.name), Some("CUTOFF"), "unchanged");
}

/// A session that is on modulator 1's ROUTING page with the picker not yet open.
fn on_routing(mode: PickerMode) -> Session {
    let mut t = track();
    t.picker = mode;
    let mut s = t.session();
    let mut b = Builder::default();
    assign(&mut b, 0.0, Key::Digit7, 0.1, 1);
    b.evs.sort_by_key(|e| e.t().0);
    feed(&mut s, &b.evs);
    assert_eq!(s.page().title, "ROUTING");
    s
}

fn hold_picker(s: &mut Session, moves: &[(f32, f32)], extra: Vec<InputEvent>) -> Vec<Command> {
    // a finger on strip 0 (TARGET) that goes through `moves` (pad coordinates) and lifts
    let mut t = 5000.0;
    let mut out = Vec::new();
    let frame = |ms: f64, x: f32, y: f32, phase: oqo_io::TouchPhase| {
        InputEvent::Touch(oqo_io::TouchFrame {
            t: oqo_io::Nanos(demo::T0 + (ms * 1e6) as u64),
            touches: vec![demo::finger(9, phase, x, y)],
        })
    };
    s.feed(
        &frame(t, moves[0].0, moves[0].1, oqo_io::TouchPhase::Began),
        &mut out,
    );
    for &(x, y) in &moves[1..] {
        t += 16.0;
        s.feed(&frame(t, x, y, oqo_io::TouchPhase::Touching), &mut out);
    }
    for e in &extra {
        s.feed(e, &mut out);
    }
    assert!(
        s.picker.is_some(),
        "the picker is open while the finger is down"
    );
    s.feed(
        &InputEvent::Touch(oqo_io::TouchFrame {
            t: oqo_io::Nanos(demo::T0 + ((t + 16.0) * 1e6) as u64),
            touches: vec![],
        }),
        &mut out,
    );
    assert!(s.picker.is_none(), "lifting closes it");
    out
}

#[test]
fn the_map_picks_by_absolute_position_previews_live_and_lift_selects() {
    let mut s = on_routing(PickerMode::Map);
    // table of modulator 1: SAW (CUTOFF RES SWEEP DETUNE), ENV (A D S R GLIDE)
    let cols = s.picker_columns(0);
    assert_eq!(
        cols.iter()
            .map(|c| (c.label.as_str(), c.entries.len()))
            .collect::<Vec<_>>(),
        [("SAW", 4), ("ENV", 5)]
    );
    let out = hold_picker(
        &mut s,
        &[(0.1, 0.95), (0.1, 0.45), (0.8, 0.95), (0.8, 0.2)],
        vec![],
    );
    let t = sets(&out, Slot::Host, mod_target(0));
    // CUTOFF is already the target (no command), then row 3 of 4 = SWEEP (choice 3), then
    // ENV's first row ATTACK (choice 5), then row 4 = GLIDE (choice 9): previewed live
    let choices: Vec<usize> = t
        .iter()
        .map(|n| HOST_PARAMS[mod_target(0)].to_plain(*n).round() as usize)
        .collect();
    assert_eq!(choices, [3, 5, 9], "{choices:?}");
    assert_eq!(s.target(0).map(|t| t.name), Some("GLIDE"));
}

#[test]
fn space_picks_a_random_target_while_the_picker_is_open_and_the_pick_is_deterministic() {
    let run = || {
        let mut s = on_routing(PickerMode::Map);
        let space = |down| demo_key(Key::Space, down);
        let out = hold_picker(
            &mut s,
            &[(0.1, 0.9), (0.1, 0.9)],
            vec![space(true), space(false)],
        );
        // no click action was sent to the modulator: the click was the dice
        assert!(!out.iter().any(|c| matches!(c, Command::Action { .. })));
        s.choice(0)
    };
    let (a, b) = (run(), run());
    assert_eq!(a, b);
    assert!(a > 0);
}

#[test]
fn the_list_variant_steps_through_the_targets_in_page_order_one_click_each() {
    let mut s = on_routing(PickerMode::List);
    let list = s.list_choices(0);
    assert_eq!(list[0], 0, "OFF is the first entry");
    assert_eq!(list.len(), 1 + 9);
    // slide down the pad: further along the list
    let clicks0 = s.clicks;
    let out = hold_picker(
        &mut s,
        &[(0.1, 0.9), (0.1, 0.8), (0.1, 0.7), (0.1, 0.6), (0.1, 0.5)],
        vec![],
    );
    let t = sets(&out, Slot::Host, mod_target(0));
    assert!(t.len() >= 4, "{t:?}");
    assert!(
        t.windows(2).all(|w| w[1] > w[0]),
        "down the pad = down the list: {t:?}"
    );
    assert_eq!(
        s.clicks - clicks0,
        t.len() as u64,
        "one haptic click per entry"
    );
    // the grave key flips between the variants
    let mut out = Vec::new();
    assert_eq!(s.picker_mode, PickerMode::List);
    s.feed(&demo_key(Key::Grave, true), &mut out);
    assert_eq!(s.picker_mode, PickerMode::Map);
}

#[test]
fn the_wobble_session_is_deterministic_and_ends_where_it_says() {
    let evs = demo::mod_events();
    let mut s = track().session();
    feed(&mut s, &evs);
    assert_eq!(s.target(0).map(|t| t.name), Some("CUTOFF"));
    assert_eq!(s.target(1).map(|t| t.name), Some("RES"));
    assert!((s.depth(0) - 0.5).abs() < 1e-5);
    assert_eq!(s.modulators_of(Slot::Instrument, 0), [0]);
    assert_eq!(s.modulators_of(Slot::Instrument, 1), [1]);
}

// ---------------------------------------------------------------- the screen

use oqo::{frames, replay};
use std::path::Path;

fn path(b: &mut Builder, ms: f64, id: u32, pts: &[(f32, f32)], keys: &[(f64, Key)]) {
    use oqo_io::{Nanos, TouchFrame, TouchPhase};
    let at = |m: f64| Nanos(demo::T0 + (m * 1e6) as u64);
    for (i, &(x, y)) in pts.iter().enumerate() {
        let phase = if i == 0 {
            TouchPhase::Began
        } else {
            TouchPhase::Touching
        };
        b.evs.push(InputEvent::Touch(TouchFrame {
            t: at(ms + i as f64 * 100.0),
            touches: vec![demo::finger(id, phase, x, y)],
        }));
    }
    let end = ms + pts.len() as f64 * 100.0;
    let last = pts[pts.len() - 1];
    b.evs.push(InputEvent::Touch(TouchFrame {
        t: at(end),
        touches: vec![demo::finger(id, TouchPhase::Ended, last.0, last.1)],
    }));
    b.evs.push(InputEvent::Touch(TouchFrame {
        t: at(end),
        touches: vec![],
    }));
    for &(m, k) in keys {
        b.key(ms + m, k, true);
        b.key(ms + m + 30.0, k, false);
    }
}

/// Renders the picker (both variants) with a held note to `scratch/picker-*/` for a
/// human/agent to look at, and checks the scene says what the picker is pointing at.
#[test]
fn the_picker_screens_render_and_name_the_highlighted_target() {
    for (mode, dir) in [
        (PickerMode::Map, "picker-map"),
        (PickerMode::List, "picker-list"),
    ] {
        let mut t = track();
        t.picker = mode;
        let mut b = Builder::default();
        b.key(0.0, Key::Z, true);
        assign(&mut b, 100.0, Key::Digit7, 0.1, 1);
        // the finger wanders over the map (or slides down the list), a click-dice in between
        let pts: Vec<(f32, f32)> = match mode {
            PickerMode::Map => vec![(0.1, 0.9), (0.1, 0.45), (0.3, 0.3), (0.7, 0.9), (0.8, 0.3)],
            PickerMode::List => (0..9).map(|i| (0.1, 0.9 - 0.07 * i as f32)).collect(),
        };
        path(&mut b, 1000.0, 9, &pts, &[(250.0, Key::Space)]);
        b.evs.sort_by_key(|e| e.t().0);
        let rp = replay::run_track(
            &b.evs,
            &t,
            48_000,
            &replay::Options {
                chunk: 256,
                snap_every: Some(0.1),
            },
        );
        // while the finger is down the scene is the picker: its header names the target
        let open: Vec<_> = rp
            .snaps
            .iter()
            .filter(|s| s.session.picker.is_some())
            .collect();
        assert!(
            open.len() >= 4,
            "{} snapshots with the picker open",
            open.len()
        );
        let mut views = t.views();
        let hud = oqo::ui::Hud { lines: vec![] };
        for s in &open {
            let scene =
                oqo::ui::build_views(&s.session, &s.snapshot, &mut views, s.secs, 0.1, &hud);
            let row = |r: usize| -> String {
                (0..oqo_gfx::scene::COLS)
                    .map(|c| scene.cells[r * oqo_gfx::scene::COLS + c].ch)
                    .collect()
            };
            let want = s
                .session
                .target(0)
                .map_or("OFF".into(), |t| format!("{} {}", t.module, t.name));
            assert!(
                row(4).contains(&format!("-> {want}")),
                "{mode:?}: header {:?} does not name {want}",
                row(4).trim()
            );
        }
        let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../scratch")
            .join(dir);
        let _ = std::fs::remove_dir_all(&dir);
        let _ = frames::render_track_frames(&rp.snaps, &t, &dir, (1280, 720));
    }
}
