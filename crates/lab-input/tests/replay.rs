use lab_input::rollover::Rollover;
use lab_input::summary::Summary;
use lab_input::{load_log, synth};
use oqo_io::{InputEvent, LogWriter};
use std::path::Path;

const FIXTURE: &str = "tests/fixtures/sample.jsonl";

#[test]
fn fixture_matches_synth_generator() {
    let mut w = LogWriter::new(Vec::new()).unwrap();
    for e in synth::events() {
        w.write(&e).unwrap();
    }
    let want = String::from_utf8(w.into_inner()).unwrap();
    let have = std::fs::read_to_string(FIXTURE).unwrap();
    assert_eq!(
        have, want,
        "regenerate: cargo run -p lab-input -- synth crates/lab-input/{FIXTURE}"
    );
}

#[test]
fn replay_fixture_summary() {
    let evs = load_log(Path::new(FIXTURE)).unwrap();
    let s = Summary::from_events(&evs);
    assert_eq!((s.key_downs, s.key_ups, s.max_keys), (5, 5, 4));
    assert_eq!((s.touch_frames, s.contacts, s.max_touches), (11, 2, 2));
    assert_eq!(s.other_keys.iter().copied().collect::<Vec<_>>(), vec![105]);
    let (mean, median) = s.touch_rate().unwrap();
    assert!(
        (mean - 125.0).abs() < 1.0 && (median - 125.0).abs() < 1.0,
        "{mean} {median}"
    );
    assert!((s.x.min - 0.1).abs() < 1e-6 && (s.x.max - 0.9).abs() < 1e-6);
}

#[test]
fn replay_fixture_rollover() {
    let evs = load_log(Path::new(FIXTURE)).unwrap();
    let mut r = Rollover::default();
    for e in &evs {
        if let InputEvent::Key(k) = e {
            r.apply(k);
        }
    }
    assert_eq!(r.results.len(), 1);
    assert!(r.results[0].ok());
}
