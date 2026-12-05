//! The module picker (M7), driven as pure key/touch logs: opening (key again, touch on a
//! blank page), hover audition with its dwell and swap gap, lift keeps, Esc / the key again
//! restores the original exactly, EMPTY, and a whole replay through the engine measured for
//! clicks, allocation and retired modules. Frames land in `scratch/module-picker/`.

use oqo::demo::{Builder, T0, card_x};
use oqo::replay::{self, Options, Sent};
use oqo::session::{DWELL_MS, SWAP_GAP_MS, Session, is_blank};
use oqo::{DEFAULT_MODULE, Track};
use oqo_engine::analysis::{stats, write_wav};
use oqo_io::{InputEvent, Key};
use oqo_module::{Command, Slot};

#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const SR: u32 = 48_000;
// Card positions come from the module id, never from a fixed x: registering a module
// changes how many cards a picker has (`oqo::demo::card_x`).
fn col_empty_x() -> f32 {
    card_x(Slot::Colour, None)
}
fn col_drive_x() -> f32 {
    card_x(Slot::Colour, Some("drive"))
}
fn saw_x() -> f32 {
    card_x(Slot::Instrument, Some("saw"))
}
fn fm_x() -> f32 {
    card_x(Slot::Instrument, Some("fm"))
}

fn saw() -> &'static oqo_module::ModuleEntry {
    &DEFAULT_MODULE
}

fn session(t: &Track) -> Session {
    let mut s = t.session();
    s.sample_rate = SR as f32;
    s
}

/// Feeds the log; returns each command with the ms (from the log start) of the event it came from.
fn run(s: &mut Session, evs: &[InputEvent]) -> Vec<(f64, Command)> {
    let mut all = Vec::new();
    let mut out = Vec::new();
    for e in evs {
        out.clear();
        s.feed(e, &mut out);
        let ms = (e.t().0 - T0) as f64 / 1e6;
        all.extend(out.drain(..).map(|c| (ms, c)));
    }
    all
}

fn tap(b: &mut Builder, ms: f64, k: Key) {
    b.tap(ms, k, 30.0);
}

/// Presses a slot's key until its picker is open from any page: another page first, so
/// the first press goes to the slot's page and the second opens the picker.
fn open(b: &mut Builder, ms: f64, k: Key) {
    tap(b, ms, Key::Digit4);
    tap(b, ms + 40.0, k);
    tap(b, ms + 80.0, k);
}

fn swaps(cmds: &[(f64, Command)]) -> Vec<(f64, Slot, &'static str)> {
    cmds.iter()
        .filter_map(|(ms, c)| match c {
            Command::Swap { slot, desc, .. } => Some((*ms, *slot, desc.id)),
            _ => None,
        })
        .collect()
}

fn clears(cmds: &[(f64, Command)]) -> Vec<(f64, Slot)> {
    cmds.iter()
        .filter_map(|(ms, c)| match c {
            Command::Clear { slot, .. } => Some((*ms, *slot)),
            _ => None,
        })
        .collect()
}

#[test]
fn the_slots_key_again_opens_its_picker_esc_and_the_key_close_it_without_grabbing_the_pad() {
    let t = Track::new(saw()).with_fx([None, None, None]);
    let mut s = session(&t);
    let mut b = Builder::default();
    tap(&mut b, 0.0, Key::Digit5); // go to the empty COLOUR page
    run(&mut s, &b.evs);
    assert!(is_blank(s.page()) && s.slot_picker.is_none());
    b.evs.clear();
    tap(&mut b, 100.0, Key::Digit5); // 5 then 5
    run(&mut s, &b.evs);
    let sp = s.slot_picker.as_ref().expect("opened");
    assert_eq!(sp.slot, Slot::Colour);
    let (key, name, noun) = oqo::session::slot_words(sp.slot);
    assert_eq!(
        format!("{key} {name}: pick {noun}"),
        "5 COLOUR: pick an effect"
    );
    let names: Vec<_> = sp.entries.iter().map(|e| e.map(|e| e.desc.name)).collect();
    assert_eq!(names[0], None, "EMPTY first");
    assert!(names.contains(&Some("DRIVE")), "then what fits: {names:?}");
    // Esc closes it and does not release the trackpad
    b.evs.clear();
    tap(&mut b, 300.0, Key::Escape);
    run(&mut s, &b.evs);
    assert!(s.slot_picker.is_none() && s.captured);
    // 5 5 5: open and close with the key
    b.evs.clear();
    tap(&mut b, 400.0, Key::Digit5);
    tap(&mut b, 500.0, Key::Digit5);
    run(&mut s, &b.evs);
    assert!(s.slot_picker.is_none(), "the key again cancels");
    // another number key cancels and goes there
    b.evs.clear();
    tap(&mut b, 600.0, Key::Digit5);
    tap(&mut b, 700.0, Key::Digit6);
    run(&mut s, &b.evs);
    assert!(s.slot_picker.is_none());
    assert_eq!(s.page().title, "SPACE");
    // slots with no module to pick (ENV, SONG) do nothing on a repeat
    b.evs.clear();
    tap(&mut b, 800.0, Key::Digit4);
    tap(&mut b, 900.0, Key::Digit4);
    run(&mut s, &b.evs);
    assert!(s.slot_picker.is_none());
}

#[test]
fn every_slot_kind_opens_with_the_right_cards() {
    let t = Track::new(saw()).with_mods([Some(&oqo_mod_lfo::ENTRY), None, None]);
    let want: [(Key, bool, &[Option<&str>]); 8] = [
        (Key::Digit1, false, &[None, Some("CHORD"), Some("ARP")]),
        (Key::Digit2, false, &[None, Some("CHORD"), Some("ARP")]),
        (
            Key::Digit3,
            false,
            &[Some("SAW"), Some("FM"), Some("PLAITS")],
        ),
        (Key::Digit5, false, &[None, Some("DRIVE")]),
        (Key::Digit6, false, &[None, Some("DELAY"), Some("REVERB")]),
        (Key::Digit7, false, &[None, Some("LFO")]),
        (Key::Digit8, false, &[None, Some("LFO")]),
        (Key::Digit0, true, &[None, Some("GLUE")]),
    ];
    for (k, shift, cards) in want {
        let mut s = session(&t);
        let mut b = Builder::default();
        if shift {
            b.key(0.0, Key::LeftShift, true);
        }
        tap(&mut b, 20.0, Key::Digit4);
        tap(&mut b, 50.0, k);
        tap(&mut b, 150.0, k);
        run(&mut s, &b.evs);
        let sp = s
            .slot_picker
            .as_ref()
            .unwrap_or_else(|| panic!("{k:?} did not open"));
        let names: Vec<_> = sp.entries.iter().map(|e| e.map(|e| e.desc.name)).collect();
        // the cards we expect, in order; other registered modules may sit between them
        let mut rest = names.iter();
        for want in cards {
            assert!(
                rest.any(|n| n == want),
                "{k:?}: {want:?} missing or out of order in {names:?}"
            );
        }
        assert_eq!(names.first(), cards.first(), "{k:?}: EMPTY / first card");
        for e in sp.entries.iter().flatten() {
            assert!(!e.desc.about.is_empty());
        }
    }
}

#[test]
fn touching_an_empty_slots_page_opens_its_picker_and_the_finger_steers_it() {
    let t = Track::new(saw());
    let mut s = session(&t);
    let mut b = Builder::default();
    tap(&mut b, 0.0, Key::Digit6);
    let delay_x = card_x(Slot::Space, Some("delay"));
    b.path(100.0, 1, &[(0.0, delay_x, 0.5), (400.0, delay_x, 0.5)]);
    let cmds = run(&mut s, &b.evs[..2]); // key down/up
    assert!(cmds.is_empty());
    let first_frame = b
        .evs
        .iter()
        .position(|e| matches!(e, InputEvent::Touch(_)))
        .unwrap();
    run(&mut s, &b.evs[2..=first_frame]);
    let sp = s
        .slot_picker
        .as_ref()
        .expect("a touch on the blank page opens it");
    assert_eq!(
        (sp.slot, sp.hover),
        (Slot::Space, 1),
        "on the DELAY card at once"
    );
    let cmds = run(&mut s, &b.evs[first_frame + 1..]);
    let sw = swaps(&cmds);
    assert_eq!(sw.len(), 1);
    assert_eq!(sw[0].2, "delay");
    assert!(
        sw[0].0 >= 100.0 + DWELL_MS as f64 && sw[0].0 < 100.0 + DWELL_MS as f64 + 20.0,
        "{sw:?}"
    );
    assert!(s.slot_picker.is_none(), "the lift closed it");
    assert_eq!(s.fx[1].map(|d| d.id), Some("delay"));
    assert_eq!(s.page().title, "ECHO", "and the page is the new module's");
}

#[test]
fn hovering_swaps_only_after_a_dwell_and_never_closer_than_the_gap() {
    let t = Track::new(saw()).with_fx([Some(&oqo_mod_drive::ENTRY), None, None]);
    // a sweep that never rests: EMPTY <-> DRIVE every 30 ms for 1.5 s, then lift on DRIVE
    let mut s = session(&t);
    let mut b = Builder::default();
    tap(&mut b, 0.0, Key::Digit5);
    tap(&mut b, 100.0, Key::Digit5);
    let mut way = Vec::new();
    for i in 0..50 {
        way.push((
            i as f64 * 30.0,
            if i % 2 == 0 {
                col_empty_x()
            } else {
                col_drive_x()
            },
            0.5,
        ));
    }
    way.push((1500.0, col_drive_x(), 0.5));
    b.path(300.0, 1, &way);
    let cmds = run(&mut s, &b.evs);
    assert!(
        swaps(&cmds).is_empty() && clears(&cmds).is_empty(),
        "nothing rests, nothing loads"
    );
    assert_eq!(s.fx[0].map(|d| d.id), Some("drive"));

    // rests of 70 ms alternate cards: every rest loads, none closer than the gap
    let mut s = session(&t);
    let mut b = Builder::default();
    tap(&mut b, 0.0, Key::Digit5);
    tap(&mut b, 100.0, Key::Digit5);
    let mut way = Vec::new();
    for i in 0..20 {
        let x = if i % 2 == 0 {
            col_empty_x()
        } else {
            col_drive_x()
        };
        way.push((i as f64 * 90.0, x, 0.5));
        way.push((i as f64 * 90.0 + 80.0, x, 0.5));
    }
    b.path(300.0, 1, &way);
    let cmds = run(&mut s, &b.evs);
    let times: Vec<f64> = cmds
        .iter()
        .filter(|(_, c)| matches!(c, Command::Swap { .. } | Command::Clear { .. }))
        .map(|(ms, _)| *ms)
        .collect();
    assert!(times.len() >= 15, "{} loads", times.len());
    for w in times.windows(2) {
        assert!(w[1] - w[0] >= SWAP_GAP_MS as f64, "{w:?}");
    }
}

#[test]
fn a_flick_that_lifts_inside_the_gap_keeps_what_was_heard() {
    let t = Track::new(saw()).with_fx([Some(&oqo_mod_drive::ENTRY), None, None]);
    let mut s = session(&t);
    let mut b = Builder::default();
    tap(&mut b, 0.0, Key::Digit5);
    tap(&mut b, 100.0, Key::Digit5);
    // rest on EMPTY (loads at ~60 ms), then flick to DRIVE and lift 8 ms later
    b.path(
        300.0,
        1,
        &[
            (0.0, col_empty_x(), 0.5),
            (72.0, col_empty_x(), 0.5),
            (73.0, col_drive_x(), 0.5),
            (81.0, col_drive_x(), 0.5),
        ],
    );
    let cmds = run(&mut s, &b.evs);
    assert_eq!(clears(&cmds).len(), 1);
    assert!(
        swaps(&cmds).is_empty(),
        "the second load would have been inside the gap"
    );
    assert!(s.fx[0].is_none(), "kept the EMPTY it was hearing");
}

/// Bit-exact params after putting the original back.
fn cutoff_drag(b: &mut Builder, ms: f64) {
    // SOUND page strip 1: CUTOFF to a non-default value
    b.drag(ms, 100.0, &[(5, 0.1, 0.2)], &[(5, 0.1, 0.8)]);
}

#[test]
fn cancel_puts_the_original_back_params_and_modulator_target_exactly() {
    let t = Track::new(saw()).with_mods([Some(&oqo_mod_lfo::ENTRY), None, None]);
    let mut s = session(&t);
    let mut b = Builder::default();
    cutoff_drag(&mut b, 50.0);
    // LFO 1 aimed at the instrument's CUTOFF by the shortcut: hold 7 and touch strip 1
    b.key(400.0, Key::Digit7, true);
    b.drag(450.0, 80.0, &[(6, 0.1, 0.5)], &[(6, 0.1, 0.5)]);
    b.key(700.0, Key::Digit7, false);
    run(&mut s, &b.evs);
    let (norm0, choice0, depth0) = (s.norm.clone(), s.choice(0), s.depth(0));
    assert!(choice0 > 0 && (norm0[0] - saw().desc.params[0].default_norm()).abs() > 0.1);
    for how in ["esc", "key"] {
        let mut b = Builder::default();
        tap(&mut b, 900.0, Key::Digit4);
        tap(&mut b, 940.0, Key::Digit3);
        tap(&mut b, 1000.0, Key::Digit3);
        // hear FM (which has no CUTOFF: the TARGET goes OFF while it is loaded)
        b.path(1100.0, 1, &[(0.0, fm_x(), 0.5), (200.0, fm_x(), 0.5)]);
        // (the path lifts; so hold the finger with a long path and cancel before it ends)
        b.evs.truncate(b.evs.len() - 2);
        let t_cancel = 1100.0 + 150.0;
        let ev_i = b
            .evs
            .partition_point(|e| (e.t().0 - T0) as f64 / 1e6 <= t_cancel);
        let mut tail = b.evs.split_off(ev_i);
        tail.clear();
        let mut cancel = Builder::default();
        match how {
            "esc" => tap(&mut cancel, t_cancel + 4.0, Key::Escape),
            _ => tap(&mut cancel, t_cancel + 4.0, Key::Digit3),
        }
        b.evs.extend(cancel.evs);
        let mut o = Builder::default();
        // the finger lifts after the cancel: it must do nothing
        o.path(
            t_cancel + 20.0,
            1,
            &[(0.0, saw_x(), 0.5), (50.0, saw_x(), 0.5)],
        );
        b.evs.extend(o.evs);
        let cmds = run(&mut s, &b.evs);
        let sw = swaps(&cmds);
        assert_eq!(
            sw.iter().map(|x| x.2).collect::<Vec<_>>(),
            ["fm", "saw"],
            "{how}: heard FM, then the original came back"
        );
        assert!(s.slot_picker.is_none());
        assert_eq!(s.desc.id, "saw");
        assert_eq!(s.norm, norm0, "{how}: params exactly");
        assert_eq!(s.choice(0), choice0, "{how}: the LFO is aimed where it was");
        assert_eq!(s.depth(0), depth0);
        // what the engine was told: the last swap carries the original's params bit for bit
        let last = cmds
            .iter()
            .rev()
            .find_map(|(_, c)| match c {
                Command::Swap {
                    params_norm, desc, ..
                } => Some((desc.id, *params_norm)),
                _ => None,
            })
            .unwrap();
        assert_eq!(last.0, "saw");
        assert_eq!(&last.1[..norm0.len()], &norm0[..], "{how}");
        // the TARGET was put back by a SetParam after the swap (the engine had dropped it to OFF)
        let tgt = oqo_engine::host_params::mod_target(0) as u16;
        assert!(cmds.iter().any(|(_, c)| matches!(c,
            Command::SetParam { addr, .. } if addr.slot == Slot::Host && addr.param == tgt)));
    }
}

#[test]
fn hopping_through_another_module_and_back_keeps_params_and_targets_like_never_leaving() {
    let t = Track::new(saw()).with_mods([Some(&oqo_mod_lfo::ENTRY), None, None]);
    let mut s = session(&t);
    let mut b = Builder::default();
    cutoff_drag(&mut b, 50.0);
    b.key(400.0, Key::Digit7, true);
    b.drag(450.0, 80.0, &[(6, 0.1, 0.5)], &[(6, 0.1, 0.5)]);
    b.key(700.0, Key::Digit7, false);
    run(&mut s, &b.evs);
    let (norm0, choice0) = (s.norm.clone(), s.choice(0));
    let mut b = Builder::default();
    tap(&mut b, 900.0, Key::Digit4);
    tap(&mut b, 940.0, Key::Digit3);
    tap(&mut b, 1100.0, Key::Digit3);
    // rest on FM, rest on SAW, lift
    b.path(
        1200.0,
        1,
        &[
            (0.0, fm_x(), 0.5),
            (150.0, fm_x(), 0.5),
            (160.0, saw_x(), 0.5),
            (330.0, saw_x(), 0.5),
        ],
    );
    let cmds = run(&mut s, &b.evs);
    assert_eq!(
        swaps(&cmds).iter().map(|x| x.2).collect::<Vec<_>>(),
        ["fm", "saw"]
    );
    assert_eq!(s.norm, norm0);
    assert_eq!(
        s.choice(0),
        choice0,
        "the LFO did not lose CUTOFF on the way through FM"
    );
}

#[test]
fn committing_to_another_module_carries_shared_params_by_id_and_drops_what_has_no_home() {
    let t = Track::new(saw()).with_mods([Some(&oqo_mod_lfo::ENTRY), None, None]);
    let mut s = session(&t);
    let mut b = Builder::default();
    b.key(100.0, Key::Digit7, true);
    b.drag(150.0, 80.0, &[(6, 0.1, 0.5)], &[(6, 0.1, 0.5)]);
    b.key(400.0, Key::Digit7, false);
    tap(&mut b, 480.0, Key::Digit4);
    tap(&mut b, 520.0, Key::Digit3);
    tap(&mut b, 560.0, Key::Digit3);
    b.path(600.0, 1, &[(0.0, fm_x(), 0.5), (200.0, fm_x(), 0.5)]);
    run(&mut s, &b.evs);
    assert_eq!(s.desc.id, "fm");
    assert_eq!(
        s.choice(0),
        0,
        "FM has no CUTOFF: the LFO is unplugged (OFF)"
    );
    assert_eq!(s.page().title, "FM");
}

#[test]
fn empty_clears_effects_sequencers_and_modulators_and_cancel_brings_them_back() {
    let t = Track::with_seqs(saw(), Some(&oqo_mod_chord::ENTRY), None)
        .with_fx([Some(&oqo_mod_drive::ENTRY), None, None])
        .with_mods([Some(&oqo_mod_lfo::ENTRY), None, None]);
    for (key, slot) in [
        (Key::Digit5, Slot::Colour),
        (Key::Digit1, Slot::Sequencer(0)),
        (Key::Digit7, Slot::Modulator(0)),
    ] {
        let mut s = session(&t);
        let mut b = Builder::default();
        tap(&mut b, 0.0, key);
        tap(&mut b, 100.0, key);
        run(&mut s, &b.evs);
        let sp = s.slot_picker.as_ref().unwrap_or_else(|| panic!("{key:?}"));
        let orig_id = sp.entries[sp.orig].unwrap().desc.id;
        // rest on EMPTY (the left card), lift
        let mut b = Builder::default();
        let x = card_x(slot, None);
        b.path(300.0, 1, &[(0.0, x, 0.5), (200.0, x, 0.5)]);
        let cmds = run(&mut s, &b.evs);
        assert_eq!(clears(&cmds), [(clears(&cmds)[0].0, slot)], "{slot:?}");
        assert!(s.modules().desc_of(slot).is_none());
        assert!(
            is_blank(s.page()),
            "{slot:?}: the slot is a blank page again"
        );
        if let Slot::Modulator(0) = slot {
            assert!(!s.mod_on[0]);
        }
        // and again, but cancel: the original module is back
        let mut s2 = session(&t);
        let mut b = Builder::default();
        tap(&mut b, 0.0, key);
        tap(&mut b, 100.0, key);
        b.path(300.0, 1, &[(0.0, x, 0.5), (400.0, x, 0.5)]);
        let cut = b.evs.len() - 2;
        let mut head: Vec<_> = b.evs[..cut].to_vec();
        let mut esc = Builder::default();
        tap(&mut esc, 560.0, Key::Escape);
        head.extend(esc.evs);
        let cmds = run(&mut s2, &head);
        assert_eq!(clears(&cmds).len(), 1);
        assert_eq!(
            swaps(&cmds).last().map(|x| x.2),
            Some(orig_id),
            "{slot:?}: swapped back"
        );
        assert_eq!(s2.modules().desc_of(slot).map(|d| d.id), Some(orig_id));
    }
}

/// A quiet held note through saw, drive, delay and glue, with the picker hopping on every
/// slot kind: the audio is measured for clicks, and nothing is dropped or left unreturned.
#[test]
fn rapid_auditioning_is_click_free_allocation_free_and_returns_every_module() {
    let t = Track::with_seqs(saw(), None, Some(&oqo_mod_arp::ENTRY))
        .with_fx([
            Some(&oqo_mod_drive::ENTRY),
            Some(&oqo_mod_delay::ENTRY),
            None,
        ])
        .with_mods([Some(&oqo_mod_lfo::ENTRY), None, None]);
    let mut b = Builder::default();
    b.key(50.0, Key::Z, true);
    // colour: hop EMPTY / DRIVE every 90 ms for 2.5 s, lift on DRIVE
    open(&mut b, 220.0, Key::Digit5);
    let hops = |n: usize, a: f32, c: f32| {
        let mut way = Vec::new();
        for i in 0..n {
            let x = if i % 2 == 0 { a } else { c };
            way.push((i as f64 * 90.0, x, 0.5));
            way.push((i as f64 * 90.0 + 80.0, x, 0.5));
        }
        way
    };
    b.path(500.0, 1, &hops(28, col_empty_x(), col_drive_x()));
    // instrument: SAW / FM
    open(&mut b, 3300.0, Key::Digit3);
    b.path(3500.0, 2, &hops(28, saw_x(), fm_x()));
    // space: the delay out and in
    open(&mut b, 6300.0, Key::Digit6);
    b.path(
        6500.0,
        3,
        &hops(
            20,
            card_x(Slot::Space, None),
            card_x(Slot::Space, Some("delay")),
        ),
    );
    // play sequencer: ARP / EMPTY / CHORD
    open(&mut b, 8500.0, Key::Digit2);
    let mut way = Vec::new();
    for i in 0..18 {
        let x = [Some("arp"), None, Some("chord")].map(|id| card_x(Slot::Sequencer(1), id))[i % 3];
        way.push((i as f64 * 90.0, x, 0.5));
        way.push((i as f64 * 90.0 + 80.0, x, 0.5));
    }
    b.path(8700.0, 4, &way);
    b.key(10_500.0, Key::Z, false);
    b.evs.sort_by_key(|e| e.t().0);

    let opt = Options {
        chunk: 256,
        snap_every: None,
    };
    let rp = replay::run_track(&b.evs, &t, SR, &opt);
    let loads: Vec<(u64, &Sent)> = rp
        .sent
        .iter()
        .filter(|(_, s)| matches!(s, Sent::Swap(..) | Sent::Clear(_)))
        .map(|(at, s)| (*at, s))
        .collect();
    assert!(loads.len() > 60, "{} loads", loads.len());
    // per slot: never closer than the gap (the engine cuts a fade short otherwise)
    for slot in [
        Slot::Colour,
        Slot::Instrument,
        Slot::Space,
        Slot::Sequencer(1),
    ] {
        let at: Vec<u64> = loads
            .iter()
            .filter(|(_, s)| matches!(s, Sent::Swap(sl, _) | Sent::Clear(sl) if *sl == slot))
            .map(|(a, _)| *a)
            .collect();
        for w in at.windows(2) {
            assert!(
                (w[1] - w[0]) as f64 / SR as f64 * 1000.0 >= SWAP_GAP_MS as f64,
                "{slot:?} {w:?}"
            );
        }
    }
    assert_eq!(rp.dropped, (0, 0), "no command rejected");
    // every module that left came back, exactly: one per load into an occupied slot (a load
    // into an empty slot gives nothing back)
    let mut occupied = [
        (Slot::Colour, true),
        (Slot::Space, true),
        (Slot::Instrument, true),
        (Slot::Sequencer(1), true),
    ];
    let mut leaving = 0;
    for (_, s) in &loads {
        let (slot, now) = match s {
            Sent::Swap(slot, _) => (*slot, true),
            Sent::Clear(slot) => (*slot, false),
            _ => unreachable!(),
        };
        let o = occupied.iter_mut().find(|(s, _)| *s == slot).unwrap();
        leaving += usize::from(o.1);
        o.1 = now;
    }
    assert_eq!(rp.retired, leaving, "{} loads", loads.len());
    let st = stats(&rp.left);
    assert_eq!((st.nan, st.denormal), (0, 0));
    assert!(st.peak < 1.0 && st.rms > 0.005, "{st:?}");

    // click detector, per slot's stretch of the log: the biggest sample step inside a load's
    // fade (the 20 ms after it, 1100 samples) vs the biggest step of the same sound anywhere
    // else in that stretch
    let n = rp.left.len();
    let mut near = vec![false; n];
    for (at, _) in &loads {
        let a = *at as usize;
        for v in near
            .iter_mut()
            .take((a + 1100).min(n))
            .skip(a.saturating_sub(48))
        {
            *v = true;
        }
    }
    let step = |i: usize| (rp.left[i] - rp.left[i - 1]).abs();
    for (name, from_s, to_s) in [
        ("colour", 0.9, 3.0),
        ("instrument", 3.9, 6.0),
        ("space", 6.9, 8.2),
        ("play seq", 9.2, 10.4),
    ] {
        let (a, z) = (
            (from_s * SR as f64) as usize,
            ((to_s * SR as f64) as usize).min(n),
        );
        let steady = (a.max(1)..z)
            .filter(|&i| !near[i] && !near[i - 1])
            .map(step)
            .fold(0.0, f32::max);
        let worst = (a.max(1)..z)
            .filter(|&i| near[i] && near[i - 1])
            .map(step)
            .fold(0.0, f32::max);
        println!(
            "click detector {name}: steady max step {steady:.4}, worst inside a fade {worst:.4}"
        );
        assert!(steady > 0.01);
        assert!(
            worst < 1.5 * steady,
            "{name}: a load clicks: {worst} vs steady {steady}"
        );
    }

    // no allocation or free on the audio thread: push the same commands and process under the guard
    let (mut e, _) = t.engine(SR as f32).unwrap();
    let mut s = session(&t);
    let t0 = rp.t0;
    let mut timed: Vec<Command> = Vec::new();
    for c in s.start() {
        timed.push(c);
    }
    let mut out = Vec::new();
    for ev in &b.evs {
        out.clear();
        s.feed(ev, &mut out);
        let at = replay::sample_of(ev.t().0, t0, SR);
        for mut c in out.drain(..) {
            c.set_at(Some(at));
            timed.push(c);
        }
    }
    let at_of = |c: &Command| match c {
        Command::SetParam { at, .. }
        | Command::Note { at, .. }
        | Command::Swap { at, .. }
        | Command::Clear { at, .. } => at.unwrap_or(0),
        _ => 0,
    };
    let mut it = timed.into_iter().peekable();
    let (mut l, mut r) = (vec![0.0f32; 64], vec![0.0f32; 64]);
    let mut retired = 0;
    let mut k = 0u64;
    while k * 64 < n as u64 {
        let end = (k + 1) * 64;
        assert_no_alloc::assert_no_alloc(|| {
            while it.peek().is_some_and(|c| at_of(c) < end) {
                if let Some(c) = it.next() {
                    e.push_command(c);
                }
            }
            e.process(&mut l, &mut r);
        });
        // the reaper's job, off the guard
        while let Some(rep) = e.poll_reply() {
            if let oqo_module::Reply::Retired(m) = rep {
                retired += 1;
                drop(m);
            }
        }
        k += 1;
    }
    assert!(
        retired > 50,
        "{retired} modules came back with the guard on"
    );
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scratch/module-picker");
    std::fs::create_dir_all(&dir).unwrap();
    write_wav(&dir.join("rapid.wav"), &rp.left, &rp.right, SR).unwrap();
}

/// The control for the click detector above: the same engine, the instrument swapped back and forth, but swaps
/// that ignore the gap (every 5 ms) are heard as clicks, so the gap is what keeps it clean.
#[test]
fn without_the_swap_gap_the_same_hopping_does_click() {
    let t = Track::new(saw()).with_fx([Some(&oqo_mod_drive::ENTRY), None, None]);
    let (mut e, _) = t.engine(SR as f32).unwrap();
    let mut s = session(&t);
    let mut b = Builder::default();
    b.key(0.0, Key::Z, true);
    let mut out = Vec::new();
    for ev in &b.evs {
        s.feed(ev, &mut out);
    }
    for c in out.drain(..) {
        e.push_command(c);
    }
    let n = SR as usize * 2;
    let (mut l, mut r) = (vec![0.0f32; n], vec![0.0f32; n]);
    let hop_every = 240; // 5 ms
    let mut k = 0usize;
    while k < n {
        let end = (k + 64).min(n);
        if k % hop_every < 64 && k > 24_000 && k < 60_000 {
            let to_empty = (k / hop_every).is_multiple_of(2);
            let mut out = Vec::new();
            s.swap_slot(
                Slot::Instrument,
                Some(if to_empty {
                    saw()
                } else {
                    oqo_modules::find("fm").unwrap()
                }),
                &mut out,
            );
            for c in out.drain(..) {
                e.push_command(c);
            }
        }
        e.process(&mut l[k..end], &mut r[k..end]);
        while e.poll_reply().is_some() {}
        k = end;
    }
    let step = |a: usize, z: usize| {
        (a + 1..z)
            .map(|i| (l[i] - l[i - 1]).abs())
            .fold(0.0f32, f32::max)
    };
    let steady = step(8_000, 22_000);
    let hopped = step(26_000, 60_000);
    println!("control: steady {steady:.4}, hopping every 5 ms {hopped:.4}");
    assert!(
        hopped > 2.0 * steady,
        "the detector does not bite: {hopped} vs {steady}"
    );
}

/// The picker's screen for an instrument, an effect, a sequencer and a modulator slot (and
/// an empty slot's page), as PNG frames to look at in `scratch/module-picker/<name>/`.
#[test]
fn the_picker_draws_cards_for_every_slot_kind() {
    let t = Track::with_seqs(saw(), Some(&oqo_mod_chord::ENTRY), None)
        .with_fx([Some(&oqo_mod_drive::ENTRY), None, None])
        .with_mods([Some(&oqo_mod_lfo::ENTRY), None, None]);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scratch/module-picker");
    // (name, slot key, card x to rest on after a first look at the current module)
    for (name, key, x) in [
        ("inst", Key::Digit3, fm_x()),
        ("fx", Key::Digit5, col_empty_x()),
        ("seq", Key::Digit2, card_x(Slot::Sequencer(1), Some("arp"))),
        ("mod", Key::Digit8, card_x(Slot::Modulator(1), Some("lfo"))),
        ("space-empty", Key::Digit6, 0.0),
    ] {
        let mut b = Builder::default();
        b.key(0.0, Key::Z, true);
        if name == "space-empty" {
            // just the blank page, then a touch that opens the picker and rests on the right card
            tap(&mut b, 300.0, key);
            let x = card_x(Slot::Space, Some("delay"));
            b.path(900.0, 1, &[(0.0, x, 0.5), (700.0, x, 0.5)]);
        } else {
            open(&mut b, 200.0, key);
            b.path(
                900.0,
                1,
                &[
                    (0.0, 0.5, 0.3),
                    (350.0, 0.5, 0.3),
                    (400.0, x, 0.6),
                    (900.0, x, 0.6),
                ],
            );
        }
        b.key(2200.0, Key::Z, false);
        b.evs.sort_by_key(|e| e.t().0);
        let rp = replay::run_track(
            &b.evs,
            &t,
            SR,
            &Options {
                chunk: 256,
                snap_every: Some(0.2),
            },
        );
        assert!(
            rp.snaps.iter().any(|s| s.session.slot_picker.is_some()),
            "{name}"
        );
        assert!(
            rp.snaps.iter().any(|s| s
                .session
                .slot_picker
                .as_ref()
                .is_some_and(|p| p.loaded != p.orig)),
            "{name}: something was heard"
        );
        let dir = root.join(name);
        let _ = std::fs::remove_dir_all(&dir); // the image reader caches by path
        let _ = oqo::frames::render_track_frames(&rp.snaps, &t, &dir, (1280, 720)).unwrap();
    }
}
