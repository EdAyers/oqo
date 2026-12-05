//! Modulation through the real engine: an LFO aimed at the saw's CUTOFF makes the
//! sound's brightness wobble at the LFO's rate, measured from the rendered audio.

use oqo_engine::analysis::{brightness_series, dominant_rate, stats};
use oqo_engine::host_params::{HOST_PARAMS, TEMPO, mod_depth, mod_target};
use oqo_module::{Command, Mods, NoteId, NoteMsg, ParamAddr, Slot};

#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const SR: u32 = 48_000;

fn track() -> oqo::Track {
    oqo::Track::new(&oqo::DEFAULT_MODULE).with_mods([Some(&oqo_mod_lfo::ENTRY), None, None])
}

fn set(slot: Slot, param: usize, plain: f32, descs: &'static [oqo_module::ParamDesc]) -> Command {
    Command::SetParam {
        addr: ParamAddr {
            track: 0,
            slot,
            param: param as u16,
        },
        norm: descs[param].to_norm(plain),
        at: Some(0),
    }
}

/// A held note for `secs` with LFO 1 on CUTOFF at `depth`, the LFO's own params as given.
fn render(secs: f32, depth: f32, bpm: f32, lfo: &[(usize, f32)], chunk: usize) -> Vec<f32> {
    let (mut e, _) = track().engine(SR as f32).unwrap();
    let lfo_descs = oqo_mod_lfo::DESC.params;
    e.push_command(Command::SetMod {
        track: 0,
        slot: 0,
        target: Some(ParamAddr {
            track: 0,
            slot: Slot::Instrument,
            param: oqo_mod_saw::p::CUTOFF as u16,
        }),
        depth,
    });
    e.push_command(set(Slot::Host, TEMPO, bpm, &HOST_PARAMS));
    // a held note at full sustain: only the filter moves
    e.push_command(set(
        Slot::Host,
        oqo_engine::host_params::ENV_SUSTAIN,
        1.0,
        &HOST_PARAMS,
    ));
    for &(i, v) in lfo {
        e.push_command(set(Slot::Modulator(0), i, v, lfo_descs));
    }
    e.push_command(Command::Note {
        track: 0,
        msg: NoteMsg::On {
            id: NoteId(1),
            degree: 0,
            chroma: 0,
            velocity: 1.0,
            mods: Mods::default(),
        },
        at: Some(0),
    });
    let n = (secs * SR as f32) as usize;
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    for (a, b) in l.chunks_mut(chunk).zip(r.chunks_mut(chunk)) {
        e.process(a, b);
    }
    assert_eq!(stats(&l).nan, 0);
    l
}

/// Frequency and purity of the brightness wobble over the last `secs - 0.5` seconds.
fn wobble(x: &[f32]) -> (f32, f32) {
    let (series, rate) = brightness_series(&x[SR as usize / 2..], SR, 0.01, 0.02);
    dominant_rate(&series, rate, 0.5, 12.0)
}

use oqo_mod_lfo::p as lp;

#[test]
fn a_synced_lfo_on_the_cutoff_wobbles_the_sound_at_the_clock_rate() {
    // RATE on the 1/8 detent: a cycle is half a beat. 120 BPM: 0.25 s = 4 Hz; 150 BPM: 5 Hz.
    // (RATE is in Hz: 4 Hz is the 1/8 at 120 BPM, 5 Hz the 1/8 at 150 BPM.)
    for (bpm, hz) in [(120.0, 4.0), (150.0, 5.0)] {
        let x = render(4.0, 0.5, bpm, &[(lp::RATE, hz)], 256);
        let (f, share) = wobble(&x);
        assert!(
            (f - hz).abs() < 0.15 && share > 0.5,
            "{bpm} bpm: wobble {f:.2} Hz (share {share:.2}), 1/8 note = {hz} Hz"
        );
    }
}

#[test]
fn a_free_lfo_wobbles_at_its_rate_and_depth_zero_does_not_wobble() {
    // RATE 3 Hz, free
    let x = render(4.0, 0.5, 120.0, &[(lp::RATE, 3.0)], 256);
    let (f, share) = wobble(&x);
    assert!((f - 3.0).abs() < 0.15 && share > 0.5, "{f} {share}");
    // no depth: the same sound without a wobble at that rate
    let flat = render(4.0, 0.0, 120.0, &[(lp::RATE, 3.0)], 256);
    let range = |x: &[f32]| {
        let (series, _) = brightness_series(&x[SR as usize / 2..], SR, 0.01, 0.04);
        series
            .iter()
            .fold((f32::MAX, 0.0f32), |(l, h), &v| (l.min(v), h.max(v)))
    };
    let (lo, hi) = range(&flat);
    let (wlo, whi) = range(&x);
    // the saw's two detuned oscillators beat, so even the flat sound's brightness
    // drifts (x1.8 measured); the wobble must dwarf that (x7 measured)
    assert!(
        (whi / wlo) / (hi / lo) > 2.5,
        "brightness range with depth 0.5 {wlo}..{whi}, with depth 0 {lo}..{hi}"
    );
}

#[test]
fn the_wobble_does_not_depend_on_the_callback_size() {
    let a = render(2.0, 0.5, 120.0, &[(lp::RATE, 4.0)], 64);
    let b = render(2.0, 0.5, 120.0, &[(lp::RATE, 4.0)], 1000);
    let c = render(2.0, 0.5, 120.0, &[(lp::RATE, 4.0)], 61);
    let peak = stats(&a).peak;
    for (n, x) in [("1000", &b), ("61", &c)] {
        let worst = a
            .iter()
            .zip(x.iter())
            .map(|(p, q)| (p - q).abs())
            .fold(0.0f32, f32::max);
        assert!(worst < 1e-4 * peak, "callback {n}: differs by {worst}");
    }
}

#[test]
fn the_target_and_depth_are_host_params_so_set_mod_is_just_sugar() {
    // the routing is two host params: setting them directly does what SetMod does
    let (t, d) = (mod_target(0), mod_depth(0));
    assert_eq!(HOST_PARAMS[t].id, "mod1.target");
    assert_eq!(HOST_PARAMS[d].id, "mod1.depth");
    let table = oqo_engine::targets::targets(
        &oqo_engine::targets::Modules {
            inst: oqo_mod_saw::ENTRY.desc,
            seqs: [None, None],
            fx: [None; 3],
            mods: [Some(oqo_mod_lfo::ENTRY.desc), None, None],
        },
        0,
    );
    let choice =
        oqo_engine::targets::choice_of(&table, Slot::Instrument, oqo_mod_saw::p::CUTOFF as u16);
    assert_eq!(choice, 1, "the saw's first param is the first target");
    let (mut e, _) = track().engine(SR as f32).unwrap();
    for (i, plain) in [(t, choice as f32), (d, 0.5)] {
        e.push_command(set(Slot::Host, i, plain, &HOST_PARAMS));
    }
    e.push_command(set(
        Slot::Modulator(0),
        lp::RATE,
        4.0,
        oqo_mod_lfo::DESC.params,
    ));
    e.push_command(Command::Note {
        track: 0,
        msg: NoteMsg::On {
            id: NoteId(1),
            degree: 0,
            chroma: 0,
            velocity: 1.0,
            mods: Mods::default(),
        },
        at: Some(0),
    });
    let mut l = vec![0.0; 2 * SR as usize];
    let mut r = l.clone();
    e.process(&mut l, &mut r);
    let (f, share) = wobble(&l);
    assert!((f - 4.0).abs() < 0.2 && share > 0.4, "{f} {share}");
}

// ---------------------------------------------------------------- the replay fixture

use oqo::replay::{self, Options};
use oqo_io::InputEvent;
use std::path::Path;

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/modulation.jsonl"
);

fn wobble_track() -> oqo::Track {
    let lfo = &oqo_mod_lfo::ENTRY;
    oqo::Track::new(&oqo::DEFAULT_MODULE).with_mods([Some(lfo), Some(lfo), Some(lfo)])
}

fn replay_wobble(chunk: usize) -> replay::Replay {
    let events: Vec<InputEvent> = oqo::load_log(Path::new(FIXTURE)).unwrap();
    replay::run_track(
        &events,
        &wobble_track(),
        SR,
        &Options {
            chunk,
            snap_every: None,
        },
    )
}

#[test]
fn wobble_fixture_matches_generator() {
    assert!(
        std::fs::read(FIXTURE).unwrap() == oqo::demo::to_jsonl(&oqo::demo::mod_events()),
        "fixture is stale: regenerate with `cargo run -p oqo -- synth {FIXTURE} --mod`"
    );
}

/// The wobble bass built with the shortcut: hold 1 + touch CUTOFF, DEPTH +0.5, RATE 4 Hz
/// (the 1/8 detent) on the LFO's page, a held note. At 120 BPM a 1/8 note is 0.25 s, so the cutoff goes
/// round 4 times a second; the brightness of the rendered audio must wobble at 4 Hz.
#[test]
fn the_shortcut_built_wobble_bass_wobbles_at_the_lfo_rate() {
    let rp = replay_wobble(256);
    let st = stats(&rp.left);
    assert_eq!((st.nan, st.denormal), (0, 0));
    assert!(st.peak > 0.05 && st.peak < 0.95, "peak {}", st.peak);
    assert_eq!(rp.dropped, (0, 0));
    // the note starts at 2.2 s of audio (2.3 s of log, which starts at 0.1 s); LFO 2 joins
    // at 4.3 s. Look at 2.7..4.2 s: cutoff only, 6 cycles.
    let x = &rp.left[(2.7 * SR as f32) as usize..(4.2 * SR as f32) as usize];
    let (series, rate) = brightness_series(x, SR, 0.01, 0.02);
    let (f, share) = dominant_rate(&series, rate, 0.5, 12.0);
    assert!(
        (f - 4.0).abs() < 0.25 && share > 0.3,
        "brightness wobbles at {f:.2} Hz (share {share:.2}); a 1/8 note at 120 BPM is 4 Hz"
    );
    // callback size does not matter, down to single frames
    for chunk in [1, 64, 1000] {
        assert!(replay_wobble(chunk).left == rp.left, "chunk {chunk}");
    }
}

#[test]
fn replaying_the_wobble_session_twice_gives_the_same_samples() {
    assert!(replay_wobble(256).left == replay_wobble(256).left);
}
