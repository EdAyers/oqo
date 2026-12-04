//! SAW on the real host (offline): every param is audible, pitch follows the
//! scale, no NaN/denormals, allocation-free.

use oqo_engine::Engine;
use oqo_engine::analysis::{brightness, pitch_hz, rms, stats};
use oqo_engine::host_params::{ENV_DECAY, ENV_SUSTAIN, HOST_PARAMS};
use oqo_mod_saw::{ENTRY, p};
use oqo_module::*;

#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const SR: f32 = 48_000.0;

fn engine() -> Engine {
    Engine::new(SR, 1, &ENTRY).unwrap().0
}

fn set(e: &mut Engine, slot: Slot, i: usize, plain: f32) {
    let d = match slot {
        Slot::Host => &HOST_PARAMS[i],
        _ => &ENTRY.desc.params[i],
    };
    e.push_command(Command::SetParam {
        addr: ParamAddr {
            track: 0,
            slot,
            param: i as u16,
        },
        norm: d.to_norm(plain),
        at: Some(0),
    });
}

fn note(e: &mut Engine, id: u64, degree: i16, at: u64) {
    e.push_command(Command::Note {
        track: 0,
        msg: NoteMsg::On {
            id: NoteId(id),
            degree,
            chroma: 0,
            velocity: 1.0,
            mods: Mods::default(),
        },
        at: Some(at),
    });
}

/// One note (degree 3 = F3, 174.6 Hz in the default C minor) with param overrides.
fn render(over: &[(usize, f32)], secs: f32) -> Vec<f32> {
    let mut e = engine();
    // start from the defaults, with the params already settled
    for (i, d) in ENTRY.desc.params.iter().enumerate() {
        set(&mut e, Slot::Instrument, i, d.default);
    }
    for &(i, v) in over {
        set(&mut e, Slot::Instrument, i, v);
    }
    let (mut l, mut r) = (vec![0.0; 4800], vec![0.0; 4800]);
    e.process(&mut l, &mut r); // let smoothing settle
    let now = e.pos();
    note(&mut e, 1, 3, now);
    let n = (secs * SR) as usize;
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    e.process(&mut l, &mut r);
    l
}

#[test]
fn pitch_follows_the_scale() {
    let x = render(&[], 0.6);
    let f = pitch_hz(&x[4800..], 48_000, 100.0, 400.0);
    let want = 440.0 * ((53.0f32 - 69.0) / 12.0).exp2(); // F3
    assert!((f - want).abs() / want < 0.02, "{f} vs {want}");
}

#[test]
fn every_param_audibly_changes_the_sound() {
    let at = |i: usize, v: f32| render(&[(i, v)], 0.6);
    // cutoff: brighter
    assert!(brightness(&at(p::CUTOFF, 6000.0)) > 2.0 * brightness(&at(p::CUTOFF, 150.0)));
    // drive: denser
    assert!(brightness(&at(p::DRIVE, 25.0)) > 1.15 * brightness(&at(p::DRIVE, 1.0)));
    // env amount: the filter opens on the attack, so a higher amount is brighter early
    let early = |v: f32| brightness(&at(p::ENV, v)[0..2400]);
    assert!(
        early(4.0) > 1.3 * early(0.0),
        "{} {}",
        early(4.0),
        early(0.0)
    );
    // resonance: sharper peak
    let res = |v: f32| {
        let x = render(&[(p::CUTOFF, 700.0), (p::RES, v)], 0.5);
        let dd: Vec<f32> = x.windows(3).map(|w| w[2] - 2.0 * w[1] + w[0]).collect();
        rms(&dd) / rms(&x)
    };
    assert!((res(8.0) - res(0.4)).abs() > 0.1 * res(0.4));
    // detune: beating -> the envelope of 10 ms windows wobbles
    let beat = |v: f32| {
        let x = at(p::DETUNE, v);
        let w: Vec<f32> = x[4800..].chunks(480).map(rms).collect();
        let m = w.iter().sum::<f32>() / w.len() as f32;
        w.iter().map(|a| (a - m).abs()).sum::<f32>() / w.len() as f32 / m
    };
    assert!(beat(7.0) > beat(0.0) + 0.02, "{} {}", beat(7.0), beat(0.0));
    // vibrato: the autocorrelation period wanders
    let wander = |v: f32| {
        let x = render(&[(p::VIBRATO, v), (p::DETUNE, 0.0), (p::RES, 0.5)], 1.2);
        let lags: Vec<usize> = (4800..x.len() - 2400)
            .step_by(1200)
            .map(|st| {
                let w = &x[st..st + 1600];
                (240..320)
                    .max_by(|&a, &b| {
                        let ac = |l: usize| (0..1200).map(|i| w[i] * w[i + l]).sum::<f32>();
                        ac(a).total_cmp(&ac(b))
                    })
                    .unwrap()
            })
            .collect();
        lags.iter().max().unwrap() - lags.iter().min().unwrap()
    };
    assert!(
        wander(90.0) >= wander(0.0) + 8,
        "{} {}",
        wander(90.0),
        wander(0.0)
    );
}

#[test]
fn host_decay_shapes_the_note() {
    let tail = |decay: f32| {
        let mut e = engine();
        set(&mut e, Slot::Host, ENV_DECAY, decay);
        set(&mut e, Slot::Host, ENV_SUSTAIN, 0.0);
        note(&mut e, 1, 3, 0);
        let (mut l, mut r) = (vec![0.0; 48_000], vec![0.0; 48_000]);
        e.process(&mut l, &mut r);
        rms(&l[24_000..])
    };
    assert!(tail(4.0) > 4.0 * tail(0.1));
}

#[test]
fn output_is_sane_polyphonic_and_allocation_free() {
    let mut e = engine();
    for (i, (id, deg)) in [
        (1u64, 0i16),
        (2, 2),
        (3, 4),
        (4, 7),
        (5, 9),
        (6, 11),
        (7, 14),
        (8, 16),
        (9, 18),
    ]
    .into_iter()
    .enumerate()
    {
        note(&mut e, id, deg, 2_000 * i as u64); // 9 notes: the 9th steals
    }
    let (mut l, mut r) = (vec![0.0; 96_000], vec![0.0; 96_000]);
    assert_no_alloc::assert_no_alloc(|| {
        for (a, b) in l.chunks_mut(64).zip(r.chunks_mut(64)) {
            e.process(a, b);
        }
    });
    let st = stats(&l);
    assert_eq!((st.nan, st.denormal), (0, 0));
    assert!(st.peak > 0.05 && st.peak <= 1.0, "peak {}", st.peak);
    assert!(l.iter().zip(&r).all(|(a, b)| a == b));
}
