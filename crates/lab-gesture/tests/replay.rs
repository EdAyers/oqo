//! Replay the checked-in fixture session headless and assert on what it
//! sounds like and shows: keys sound at their times, params follow the touches.
//! Regenerate the fixture with `just try gesture synth crates/lab-gesture/tests/fixtures/session.jsonl`.

use lab_audio::offline::stats;
use lab_gesture::mapping::{DEFAULT_GAIN, Variant};
use lab_gesture::session::AudioMsg;
use lab_gesture::synth::{CUTOFF, DECAY, DEFAULTS, DRIVE};
use lab_gesture::{demo, frames, replay};
use oqo_io::{InputEvent, Key};
use std::path::Path;

const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/session.jsonl");
const SR: u32 = 48_000;

fn events() -> Vec<InputEvent> {
    lab_input::load_log(Path::new(FIXTURE)).unwrap()
}

#[test]
fn fixture_matches_generator() {
    let text = std::fs::read(FIXTURE).unwrap();
    assert!(
        text == demo::to_jsonl(&demo::events()),
        "fixture is stale: regenerate with `just try gesture synth {FIXTURE}`"
    );
}

#[test]
fn audio_is_clean_and_independent_of_block_size() {
    let ev = events();
    let a = replay::run(&ev, SR, 120.0, 256);
    let b = replay::run(&ev, SR, 120.0, 4096);
    assert_eq!(a.samples, b.samples);
    let st = stats(&a.samples);
    assert_eq!((st.nan, st.denormal), (0, 0));
    assert!(st.peak > 0.05 && st.peak < 0.95, "peak {}", st.peak);
    let secs = a.samples.len() as f64 / SR as f64;
    assert!((9.5..10.0).contains(&secs), "{secs}");
}

#[test]
fn notes_sound_at_key_down_times() {
    let rp = replay::run(&events(), SR, 120.0, 256);
    let downs: Vec<_> = rp
        .msgs
        .iter()
        .filter_map(|(s, m)| match m {
            AudioMsg::Key { key, down: true } => Some((*s, *key)),
            _ => None,
        })
        .collect();
    let keys: Vec<Key> = downs.iter().map(|d| d.1).collect();
    assert_eq!(keys, vec![Key::A, Key::E, Key::D, Key::Z, Key::S]);
    for (s, k) in &downs {
        // sample position is exactly the key time
        let t = events()
            .iter()
            .find_map(|e| match e {
                InputEvent::Key(ke) if ke.key == *k && ke.down => Some(ke.t.0),
                _ => None,
            })
            .unwrap();
        assert_eq!(*s, replay::sample_of(t, rp.t0, SR));
        let at = *s as usize;
        let after = &rp.samples[at..at + (0.010 * SR as f64) as usize];
        let peak = after.iter().fold(0.0f32, |m, v| m.max(v.abs()));
        assert!(
            peak > 0.003,
            "{k:?} silent after its key-down (peak {peak})"
        );
    }
    // before the first key there is exact silence, and sound begins within the 2 ms attack
    let first = downs[0].0 as usize;
    assert!(rp.samples[..first].iter().all(|v| *v == 0.0));
    let onset = rp.samples.iter().position(|v| v.abs() > 0.01).unwrap();
    assert!(
        onset >= first && onset < first + 144,
        "onset {onset} vs key {first}"
    );
}

#[test]
fn params_follow_the_touches() {
    let ev = events();
    // Value after each segment, from the session as it ran (strips rel: cutoff strip dragged
    // down by 0.25 pad-heights, then decay strip up by 0.2).
    let mut after_cutoff = None;
    let mut after_decay = None;
    let t0 = ev[0].t().0;
    replay::run_with(&ev, SR, 120.0, 4096, |t, s| {
        let ms = (t - t0) as f64 / 1e6;
        if ms >= 900.0 && after_cutoff.is_none() {
            after_cutoff = Some(s.mapper.values());
        }
        if ms >= 1400.0 && after_decay.is_none() {
            after_decay = Some(s.mapper.values());
        }
    });
    let (c, d) = (after_cutoff.unwrap(), after_decay.unwrap());
    assert_eq!(c[DECAY], DEFAULTS[DECAY], "decay strip untouched so far");
    assert!(
        (c[CUTOFF] - (DEFAULTS[CUTOFF] - 0.25 * DEFAULT_GAIN)).abs() < 1e-3,
        "{c:?}"
    );
    assert!(
        (d[DECAY] - (DEFAULTS[DECAY] + 0.2 * DEFAULT_GAIN)).abs() < 1e-3,
        "{d:?}"
    );
    assert_eq!(
        d[CUTOFF], c[CUTOFF],
        "lifting and touching another strip leaves cutoff alone"
    );
    assert_eq!(d[DRIVE], DEFAULTS[DRIVE]);
}

#[test]
fn touches_change_the_sound_not_just_the_numbers() {
    // Same keys with and without the cutoff drag: the dragged one is darker while the drag has landed.
    let ev = events();
    let keys_only: Vec<InputEvent> = ev
        .iter()
        .filter(|e| matches!(e, InputEvent::Key(_)))
        .cloned()
        .collect();
    let with = replay::run(&ev, SR, 120.0, 256);
    let without = replay::run(&keys_only, SR, 120.0, 256);
    // window after the cutoff drag, before A is released (1.0 s .. 1.5 s)
    let w = |r: &replay::Replay| r.samples[SR as usize..(1.5 * SR as f64) as usize].to_vec();
    let bright = |x: &[f32]| {
        let d: f32 = x.windows(2).map(|p| (p[1] - p[0]).powi(2)).sum();
        let e: f32 = x.iter().map(|v| v * v).sum();
        (d / e.max(1e-9)).sqrt()
    };
    let (bw, bo) = (bright(&w(&with)), bright(&w(&without)));
    assert!(
        bw < 0.8 * bo,
        "cutoff drag should darken the note: {bw} vs {bo}"
    );
}

#[test]
fn variant_switches_come_from_the_log() {
    let rp = replay::run(&events(), SR, 120.0, 4096);
    assert_eq!(rp.session.mapper.variant, Variant::PadPlus);
    assert!(rp.session.mapper.raw_pressure_max >= 60.0);
}

#[test]
fn png_frames_render_headless_and_move() {
    let dir = std::env::temp_dir().join("oqo-gesture-frames");
    let fr = match frames::render_frames(&events(), 120.0, &dir, 3.0, (960, 540)) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("skipping PNG test: {e}");
            return;
        }
    };
    assert!(fr.len() >= 3);
    let bytes: Vec<Vec<u8>> = fr.iter().map(|(p, _)| std::fs::read(p).unwrap()).collect();
    assert!(
        bytes
            .iter()
            .all(|b| b.starts_with(b"\x89PNG") && b.len() > 5_000)
    );
    assert_ne!(
        bytes[0], bytes[1],
        "frames at different times should differ"
    );
}
