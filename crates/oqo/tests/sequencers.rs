//! The chord > arp session (`oqo synth --seq`), replayed headless through the real
//! session and engine: notes land on the beat grid, follow the tempo change, end
//! cleanly, and the replay is deterministic.

use oqo::replay::{self, Options, Sent};
use oqo::{Track, demo};
use oqo_engine::analysis::stats;
use oqo_engine::host_params::{HOST_PARAMS, TEMPO};
use oqo_io::InputEvent;
use oqo_module::{NoteMsg, Slot};
use std::path::Path;

#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/sequencers.jsonl"
);
const SR: u32 = 48_000;

fn track() -> Track {
    Track::with_seqs(
        &oqo::DEFAULT_MODULE,
        Some(&oqo_mod_chord::ENTRY),
        Some(&oqo_mod_arp::ENTRY),
    )
}

fn events() -> Vec<InputEvent> {
    oqo::load_log(Path::new(FIXTURE)).unwrap()
}

fn run(chunk: usize) -> replay::Replay {
    replay::run_track(
        &events(),
        &track(),
        SR,
        &Options {
            chunk,
            snap_every: None,
        },
    )
}

#[test]
fn fixture_matches_generator() {
    let text = std::fs::read(FIXTURE).unwrap();
    assert!(
        text == demo::to_jsonl(&demo::seq_events()),
        "fixture is stale: regenerate with `cargo run -p oqo -- synth {FIXTURE} --seq`"
    );
}

/// Beat position of sample `s`, from the TEMPO commands the replay sent.
fn beat_at(rp: &replay::Replay, s: u64) -> f64 {
    let mut tempo = 120.0f64;
    let (mut at, mut beat) = (0u64, 0.0f64);
    for (t, m) in &rp.sent {
        if let Sent::Param(a, norm) = m
            && a.slot == Slot::Host
            && a.param as usize == TEMPO
            && *t <= s
        {
            beat += (*t - at) as f64 * tempo / 60.0 / SR as f64;
            at = *t;
            tempo = HOST_PARAMS[TEMPO].to_plain(*norm).round() as f64;
        }
    }
    beat + (s - at) as f64 * tempo / 60.0 / SR as f64
}

fn arp_ons(rp: &replay::Replay) -> Vec<(u64, i16)> {
    rp.tap
        .iter()
        .filter_map(|(t, m)| match m {
            NoteMsg::On { id, degree, .. } if id.0 >> 40 == 1 => Some((*t, *degree)),
            _ => None,
        })
        .collect()
}

#[test]
fn arp_notes_land_on_the_beat_grid_through_a_tempo_change() {
    let rp = run(256);
    let ons = arp_ons(&rp);
    assert!(ons.len() > 30, "{} arp notes", ons.len());
    // the key goes down at sample 0, which is on the grid: the first step plays at
    // once (a key at a step's own sample is in time for it), degree 0 of the
    // chord (C minor triad: 0 2 4)
    assert_eq!(ons[0], (0, 0));
    assert_eq!(
        ons.iter().take(6).map(|o| o.1).collect::<Vec<_>>(),
        [0, 2, 4, 0, 2, 4]
    );
    // every arp note is on the 1/16 grid of the clock, to within a sample and a half
    // (1/16 for the first rate, 1/8 later: both are multiples of 1/16)
    let tempo_changed_at = rp
        .sent
        .iter()
        .find_map(|(t, m)| {
            matches!(m, Sent::Param(a, _) if a.param as usize == TEMPO && a.slot == Slot::Host)
                .then_some(*t)
        })
        .expect("the demo changes the tempo");
    let (mut before, mut after) = (0, 0);
    for &(t, _) in &ons {
        let b = beat_at(&rp, t) * 4.0;
        let fpb16 = SR as f64 * 60.0 / 120.0 / 4.0; // the slowest tempo: samples per 1/16
        assert!(
            (b - b.round()).abs() * fpb16 <= 1.5,
            "arp note at sample {t} is {b} sixteenths in"
        );
        if t < tempo_changed_at {
            before += 1;
        } else {
            after += 1;
        }
    }
    assert!(
        before > 10 && after >= 3,
        "{before} before, {after} after the tempo change"
    );
    // the rate changed from 1/16 to 1/8: later neighbours are twice as far apart at the same tempo
    let gaps: Vec<u64> = ons.windows(2).map(|w| w[1].0 - w[0].0).collect();
    assert!(gaps.contains(&6000), "{gaps:?}");
    assert!(gaps.contains(&12_000), "{gaps:?}");
    // faster once the tempo moves: a 1/8 shorter than 12000 samples
    assert!(gaps.iter().any(|&g| g > 9_000 && g < 11_900), "{gaps:?}");
}

#[test]
fn every_note_ends_and_the_latch_holds_then_releases() {
    let rp = run(256);
    let mut open: Vec<u64> = Vec::new();
    for (_, m) in &rp.tap {
        match m {
            NoteMsg::On { id, .. } => {
                assert!(!open.contains(&id.0), "id {} started twice", id.0);
                open.push(id.0);
            }
            NoteMsg::Off { id } => {
                let i = open
                    .iter()
                    .position(|o| o == &id.0)
                    .expect("Off without On");
                open.remove(i);
            }
            _ => {}
        }
    }
    assert!(open.is_empty(), "stuck notes: {open:?}");
    // the key is released at 5.5 s but the LATCH (Space at 3.9 s) keeps the arp
    // going until it is clicked off at 7.4 s
    let ons = arp_ons(&rp);
    let at = |s: f64| (s * SR as f64) as u64;
    assert!(
        ons.iter()
            .filter(|o| o.0 > at(5.6) && o.0 < at(7.2))
            .count()
            > 4
    );
    assert!(
        ons.iter().all(|o| o.0 < at(7.4) + 12_000 || o.0 > at(7.9)),
        "the arp keeps going after the latch is clicked off"
    );
    // the ctrl+X note (7.95 s): a 7th chord on degree 1 (1 3 5 7) although SIZE is TRIAD
    let late: Vec<i16> = ons.iter().filter(|o| o.0 > at(7.9)).map(|o| o.1).collect();
    assert!(late.starts_with(&[1, 3, 5, 7]), "{late:?}");
}

#[test]
fn audio_is_clean_deterministic_and_independent_of_callback_size() {
    let a = run(256);
    let st = stats(&a.left);
    assert_eq!((st.nan, st.denormal), (0, 0));
    assert!(st.peak > 0.05 && st.peak < 0.95, "peak {}", st.peak);
    assert_eq!(a.dropped, (0, 0));
    for chunk in [1, 64, 1000] {
        let b = run(chunk);
        assert!(a.left == b.left, "audio differs with callback size {chunk}");
        assert!(a.tap == b.tap, "notes differ with callback size {chunk}");
    }
}
