//! Numbered pages: every slot has one number key that goes to it from anywhere, and the
//! modulator keys (7/8/9) double as the modulation shortcut when a strip is touched.

use oqo::Track;
use oqo::demo::Builder;
use oqo::session::Session;
use oqo_io::{InputEvent, Key};
use oqo_module::{Command, Slot};

#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

fn full() -> Track {
    let lfo = &oqo_mod_lfo::ENTRY;
    Track::with_seqs(
        &oqo_mod_saw::ENTRY,
        Some(&oqo_mod_chord::ENTRY),
        Some(&oqo_mod_arp::ENTRY),
    )
    .with_mods([Some(lfo), Some(lfo), None])
    .with_fx([
        Some(&oqo_mod_drive::ENTRY),
        Some(&oqo_mod_delay::ENTRY),
        Some(&oqo_mod_glue::ENTRY),
    ])
}

fn ev(k: Key, down: bool) -> InputEvent {
    let mut b = Builder::default();
    b.key(0.0, k, down);
    b.evs.remove(0)
}

fn tap(s: &mut Session, k: Key) -> Vec<Command> {
    let mut out = Vec::new();
    s.feed(&ev(k, true), &mut out);
    s.feed(&ev(k, false), &mut out);
    out
}

fn tap_shift(s: &mut Session, k: Key) {
    let mut out = Vec::new();
    s.feed(&ev(Key::LeftShift, true), &mut out);
    tap(s, k);
    s.feed(&ev(Key::LeftShift, false), &mut out);
}

const DIGITS: [Key; 10] = [
    Key::Digit0,
    Key::Digit1,
    Key::Digit2,
    Key::Digit3,
    Key::Digit4,
    Key::Digit5,
    Key::Digit6,
    Key::Digit7,
    Key::Digit8,
    Key::Digit9,
];

#[test]
fn each_number_key_goes_to_its_slot() {
    let mut s = full().session();
    let want = [
        (Key::Digit1, "CHORD", Slot::Sequencer(0)),
        (Key::Digit2, "ARP", Slot::Sequencer(1)),
        (Key::Digit3, "SOUND", Slot::Instrument),
        (Key::Digit4, "ENV", Slot::Host),
        (Key::Digit5, "DRIVE", Slot::Colour),
        (Key::Digit6, "ECHO", Slot::Space),
        (Key::Digit7, "WAVE", Slot::Modulator(0)),
        (Key::Digit8, "WAVE", Slot::Modulator(1)),
        (Key::Digit9, "MOD 3", Slot::Modulator(2)), // empty slot: a blank page
        (Key::Digit0, "SONG", Slot::Host),
    ];
    for (k, title, slot) in want {
        tap(&mut s, k);
        assert_eq!((s.page().title, s.page().slot), (title, slot), "{k:?}");
    }
    tap_shift(&mut s, Key::Digit0);
    assert_eq!((s.page().title, s.page().slot), ("GLUE", Slot::Master));
}

#[test]
fn a_number_leads_to_the_same_page_from_every_page() {
    let mut s = full().session();
    // modulators exist from the moment their key is used
    tap(&mut s, Key::Digit7);
    tap(&mut s, Key::Digit8);
    let n = s.pages.len();
    for from in 0..n {
        for k in DIGITS {
            // the shortcut: the page the key leads to does not depend on where you were
            let mut a = s.clone();
            a.page = from;
            tap(&mut a, k);
            let mut b = s.clone();
            b.page = (from + 3) % n;
            tap(&mut b, k);
            assert_eq!(
                a.pages[a.page].title, b.pages[b.page].title,
                "{k:?} from {from}"
            );
            assert_eq!(a.pages[a.page].slot, b.pages[b.page].slot);
        }
    }
}

#[test]
fn shift_plus_number_is_that_pages_shift_layer() {
    let mut s = full().session();
    tap_shift(&mut s, Key::Digit4);
    // (the layer shows only while shift is held)
    let mut out = Vec::new();
    s.feed(&ev(Key::LeftShift, true), &mut out);
    tap(&mut s, Key::Digit4);
    assert_eq!(s.page().title, "SETTINGS");
    tap(&mut s, Key::Digit7);
    assert_eq!(s.page().title, "ROUTING");
    s.feed(&ev(Key::LeftShift, false), &mut out);
    assert_eq!(s.page().title, "WAVE");
}

#[test]
fn a_tap_on_a_modulator_key_goes_to_its_page_and_a_hold_with_a_touch_aims_it() {
    let mut s = full().session();
    assert!(!s.pages.iter().any(|p| p.title == "WAVE"));
    // tap 7: its page appears (a filled slot joins) and the screen is on it
    tap(&mut s, Key::Digit7);
    assert_eq!(s.page().slot, Slot::Modulator(0));
    assert_eq!(s.choice(0), 0, "going there aims nothing");
    // hold 8 and touch strip 1 of the page you are on: it aims there; no page turn on release
    tap(&mut s, Key::Digit3);
    let mut b = Builder::default();
    b.key(0.0, Key::Digit8, true);
    b.drag(50.0, 100.0, &[(1, 0.35, 0.5)], &[(1, 0.35, 0.5)]);
    b.key(300.0, Key::Digit8, false);
    let mut out = Vec::new();
    for e in &b.evs {
        s.feed(e, &mut out);
    }
    assert_eq!(s.target(1).map(|t| t.name), Some("RES"));
    assert_eq!(s.page().title, "ROUTING", "the shortcut lands on ROUTING");
    // and while the key is held, the page has not moved yet
    let mut s = full().session();
    s.feed(&ev(Key::Digit8, true), &mut out);
    assert_eq!(s.page().title, "SOUND");
    s.feed(&ev(Key::Digit8, false), &mut out);
    assert_eq!(s.page().slot, Slot::Modulator(1));
}

#[test]
fn empty_slots_are_blank_pages_and_do_nothing_wrong() {
    let mut s = Track::new(&oqo_mod_saw::ENTRY).session();
    for (k, title) in [
        (Key::Digit1, "SHAPE"),
        (Key::Digit2, "PLAY"),
        (Key::Digit5, "COLOUR"),
        (Key::Digit6, "SPACE"),
        (Key::Digit7, "MOD 1"),
    ] {
        tap(&mut s, k);
        assert_eq!(s.page().title, title);
        assert!(oqo::session::is_blank(s.page()));
    }
    // a strip touch there does nothing, = is not bound any more, Space does not click a
    // missing module
    tap(&mut s, Key::Digit1);
    let mut out = tap(&mut s, Key::Equal);
    assert!(out.is_empty() && s.slot_picker.is_none());
    out = tap(&mut s, Key::Space);
    assert!(out.iter().all(|c| matches!(
        c,
        Command::Action {
            slot: Slot::Instrument,
            ..
        }
    )));
    let mut b = Builder::default();
    b.drag(0.0, 100.0, &[(1, 0.1, 0.2)], &[(1, 0.1, 0.8)]);
    out.clear();
    for e in &b.evs {
        s.feed(e, &mut out);
    }
    assert!(out.is_empty());
}

#[test]
fn arrows_still_step_through_the_ring_and_up_down_do_nothing() {
    let mut s = full().session();
    let p0 = s.page;
    tap(&mut s, Key::Right);
    assert_ne!(s.page, p0);
    let p1 = s.page;
    tap(&mut s, Key::Down);
    tap(&mut s, Key::Up);
    assert_eq!(s.page, p1);
}
