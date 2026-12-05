#![allow(clippy::needless_range_loop)]
//! The harness plays PLAITS at its default model only. This plays *every* model on the real
//! host (offline): finite, audible, not clipping hard, allocation-free (the allocator aborts),
//! and prints the CPU per voice of each. `cargo test -p oqo-mod-plaits --release -- --nocapture`.
//! Also renders `scratch/dsp/plaits-models.wav` (a phrase per model) for Ed's ears.

use oqo_engine::Engine;
use oqo_engine::analysis::{stats, write_wav};
use oqo_mod_plaits::{ENTRY, p};
use oqo_module::*;
use std::time::Instant;

#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const SR: f32 = 48_000.0;

fn labels() -> &'static [&'static str] {
    match ENTRY.desc.params[p::MODEL].kind {
        ParamKind::Stepped { labels } => labels,
        _ => unreachable!(),
    }
}

fn set(e: &mut Engine, i: usize, plain: f32) {
    let d = &ENTRY.desc.params[i];
    e.push_command(Command::SetParam {
        addr: ParamAddr {
            track: 0,
            slot: Slot::Instrument,
            param: i as u16,
        },
        norm: d.to_norm(plain),
        at: Some(0),
    });
}

fn on(e: &mut Engine, id: u64, degree: i16, at: u64) {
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

fn off(e: &mut Engine, id: u64, at: u64) {
    e.push_command(Command::Note {
        track: 0,
        msg: NoteMsg::Off { id: NoteId(id) },
        at: Some(at),
    });
}

/// A phrase: one note, then a three-note chord, then silence for the tail. Returns the audio
/// and the seconds the render took.
fn phrase(model: usize, params: [f32; 3], voices: usize) -> (Vec<f32>, Vec<f32>, f64) {
    oqo_engine::enable_ftz(); // the audio thread does (contract section 9)
    let (mut e, _) = Engine::new(SR, 1, &ENTRY).unwrap();
    set(&mut e, p::MODEL, model as f32);
    set(&mut e, p::HARM, params[0]);
    set(&mut e, p::TIMBRE, params[1]);
    set(&mut e, p::MORPH, params[2]);
    let (mut l, mut r) = (vec![0.0; 4800], vec![0.0; 4800]);
    e.process(&mut l, &mut r);
    let t = e.pos();
    let s = SR as u64;
    on(&mut e, 1, 3, t);
    off(&mut e, 1, t + s * 6 / 10);
    for k in 0..voices {
        let id = 10 + k as u64;
        on(&mut e, id, 3 + 2 * k as i16, t + s);
        off(&mut e, id, t + s * 18 / 10);
    }
    let n = (SR * 2.8) as usize;
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    let t0 = Instant::now();
    // 480-frame callbacks like the app
    for (lc, rc) in l.chunks_mut(480).zip(r.chunks_mut(480)) {
        e.process(lc, rc);
    }
    (l, r, t0.elapsed().as_secs_f64())
}

#[test]
fn every_model_is_finite_audible_and_allocation_free() {
    let names = labels();
    assert_eq!(names.len(), 24);
    let mut report = String::new();
    for m in 0..24 {
        // default knobs, and the corners of the other three
        for params in [
            [0.5; 3],
            [0.0; 3],
            [1.0; 3],
            [0.1, 0.9, 0.5],
            [0.9, 0.1, 0.5],
        ] {
            let (l, r, _) = phrase(m, params, 3);
            for (side, x) in [("L", &l), ("R", &r)] {
                let s = stats(x);
                assert_eq!(s.nan, 0, "{} {params:?} {side}: NaN/inf", names[m]);
                assert_eq!(s.denormal, 0, "{} {params:?} {side}: denormals", names[m]);
                assert!(
                    s.peak <= 1.0 + 1e-6,
                    "{} {params:?}: peak {}",
                    names[m],
                    s.peak
                );
            }
            if params == [0.5; 3] {
                let s = stats(&l[..(SR as usize * 2)]);
                assert!(
                    s.peak > 0.01,
                    "{}: silent at default (peak {})",
                    names[m],
                    s.peak
                );
                let dur = 2.8;
                // CPU of the whole phrase = up to 3 voices (+ release tails)
                let (_, _, secs) = phrase(m, params, 3);
                report += &format!(
                    "{:>8}  peak {:.2} rms {:.3}  {:.2}% of a core (<=3 voices)\n",
                    names[m],
                    s.peak,
                    s.rms,
                    100.0 * secs / dur
                );
            }
        }
    }
    println!("{report}");
}

#[test]
fn render_every_model_to_a_wav() {
    let names = labels();
    let (mut l, mut r) = (Vec::new(), Vec::new());
    for m in 0..24 {
        let (pl, pr, _) = phrase(m, [0.5; 3], 3);
        l.extend_from_slice(&pl);
        r.extend_from_slice(&pr);
        println!("{:>6.1}s {}", l.len() as f32 / SR - 2.8, names[m]);
    }
    std::fs::create_dir_all("../../scratch/dsp").unwrap();
    write_wav(
        std::path::Path::new("../../scratch/dsp/plaits-models.wav"),
        &l,
        &r,
        48_000,
    )
    .unwrap();
}

#[test]
fn pitched_models_play_the_note() {
    use oqo_engine::analysis::pitch_hz;
    let names = labels();
    let want = 440.0 * ((53.0f32 - 69.0) / 12.0).exp2(); // degree 3 in C minor from C3: F3
    let mut out = String::new();
    for m in 0..24 {
        let (l, _, _) = phrase(m, [0.5; 3], 0);
        let f = pitch_hz(&l[2400..28_800], 48_000, 80.0, 700.0);
        let cents = 1200.0 * (f / want).log2();
        if [
            "VA", "VCF", "PD", "WSHAPE", "ADD", "WAVES", "GRAIN", "TERRAIN",
        ]
        .contains(&names[m])
        {
            assert!(cents.abs() < 15.0, "{}: {cents} cents off", names[m]);
        }
        out += &format!(
            "{:>8} {:7.1} Hz ({:+.0} cents)\n",
            names[m],
            f,
            1200.0 * (f / want).log2()
        );
    }
    println!("want {want:.1} Hz\n{out}");
}

#[test]
fn voice_memory() {
    println!(
        "mi_plaits_dsp::voice::Voice = {} KiB per PLAITS voice",
        std::mem::size_of::<mi_plaits_dsp::voice::Voice>() / 1024
    );
}
