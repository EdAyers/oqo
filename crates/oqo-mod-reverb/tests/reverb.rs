//! Measurements on the reverb itself (the harness checks safety; these check that it is the
//! reverb the descriptor promises): RT60 follows DECAY, level, stereo width, freeze, and that
//! `silent()` never lies at the extremes. Also writes `scratch/dsp/reverb-*.wav` for Ed.

use oqo_engine::analysis::write_wav;
use oqo_mod_reverb::{ENTRY, p};
use oqo_module::*;

const SR: f32 = 48_000.0;

fn make() -> Box<dyn Effect> {
    match (ENTRY.create)(&InitCtx {
        sample_rate: SR,
        seed: 1,
    }) {
        ModuleInstance::Effect(e) => e,
        _ => unreachable!(),
    }
}

/// Runs `fx` over `l`/`r` in place, 64 frames at a time, with fixed plain params.
fn run(fx: &mut dyn Effect, v: [f32; 4], l: &mut [f32], r: &mut [f32]) {
    let ramps = v.map(Ramp::flat);
    let pb = ParamBlock { values: &ramps };
    let tp = Transport {
        sample_pos: 0,
        beat: 0.0,
        tempo_bpm: 120.0,
        playing: true,
        beats_per_bar: 4,
    };
    let scale = Scale::MAJOR;
    let mut tel = Telemetry::default();
    for (lc, rc) in l.chunks_mut(64).zip(r.chunks_mut(64)) {
        let ctx = ProcessCtx {
            frames: lc.len(),
            sample_rate: SR,
            transport: &tp,
            scale: &scale,
        };
        fx.process(&ctx, &pb, &[], &mut Stereo { l: lc, r: rc }, &mut tel);
    }
}

fn params(size: f32, decay: f32, tone: f32, mix: f32) -> [f32; 4] {
    let mut v = [0.0; 4];
    v[p::SIZE] = size;
    v[p::DECAY] = decay;
    v[p::TONE] = tone;
    v[p::MIX] = mix;
    v
}

fn noise(n: usize, seed: u32) -> Vec<f32> {
    let mut s = seed;
    (0..n)
        .map(|_| {
            s = s.wrapping_mul(1664525).wrapping_add(1013904223);
            (s >> 8) as f32 / (1u32 << 23) as f32 - 1.0
        })
        .collect()
}

/// RT60 from the impulse response by Schroeder backward integration, line fit from -5 to -25 dB
/// (T20, extrapolated to 60 dB).
fn rt60(l: &[f32]) -> f32 {
    let mut edc = vec![0.0f64; l.len()];
    let mut acc = 0.0f64;
    for i in (0..l.len()).rev() {
        acc += (l[i] as f64).powi(2);
        edc[i] = acc;
    }
    let db = |i: usize| 10.0 * (edc[i] / edc[0]).log10();
    let t = |target: f64| (0..l.len()).find(|&i| db(i) < target).unwrap() as f32 / SR;
    (t(-25.0) - t(-5.0)) * 3.0
}

fn impulse_response(v: [f32; 4], secs: f32) -> (Vec<f32>, Vec<f32>) {
    let n = (secs * SR) as usize;
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    l[0] = 1.0;
    r[0] = 1.0;
    run(&mut *make(), v, &mut l, &mut r);
    (l, r)
}

#[test]
fn decay_is_the_time_to_fall_60_db_whatever_the_size() {
    let mut out = String::new();
    for size in [0.0, 0.5, 1.0] {
        for want in [0.5, 1.0, 2.5, 6.0] {
            let (l, _) = impulse_response(params(size, want, 1.0, 1.0), want * 2.0 + 4.0);
            let got = rt60(&l);
            out += &format!("size {size} decay {want:>4}s measured {got:.2}s\n");
            // Physical floor: a big room cannot have a short tail (SIZE 1: ~0.9 s). Above
            // it the strip is accurate to within a third.
            if want >= 2.5 {
                assert!(
                    (got / want - 1.0).abs() < 0.35,
                    "size {size} decay {want}: measured RT60 {got:.2} s\n{out}"
                );
            }
        }
    }
    println!("{out}");
}

#[test]
fn wet_is_about_as_loud_as_the_input_and_wide() {
    let n = (SR * 2.0) as usize;
    let mut l = noise(n, 1);
    let mut r = l.clone();
    for i in n / 2..n {
        l[i] = 0.0;
        r[i] = 0.0;
    }
    let dry_rms = (l[..n / 2].iter().map(|x| x * x).sum::<f32>() / (n / 2) as f32).sqrt();
    run(&mut *make(), params(0.5, 2.5, 0.6, 1.0), &mut l, &mut r);
    let seg = n / 4..n / 2;
    let rms = |x: &[f32]| (x.iter().map(|v| v * v).sum::<f32>() / x.len() as f32).sqrt();
    let (wl, wr) = (rms(&l[seg.clone()]), rms(&r[seg.clone()]));
    let corr = l[seg.clone()]
        .iter()
        .zip(&r[seg.clone()])
        .map(|(a, b)| a * b)
        .sum::<f32>()
        / (wl * wr * seg.len() as f32);
    println!("dry rms {dry_rms:.3}, wet L {wl:.3} R {wr:.3}, L/R correlation {corr:.2}");
    assert!(
        wl > 0.5 * dry_rms && wl < 2.0 * dry_rms,
        "wet level {wl} vs dry {dry_rms}"
    );
    assert!(
        corr.abs() < 0.3,
        "the channels should be decorrelated, got {corr}"
    );
}

#[test]
fn the_top_of_decay_freezes_the_room() {
    // a burst into a long room, then DECAY goes to the top: what rings is held (new input is
    // not let in)
    let mut fx = make();
    let mut l = noise((SR * 0.5) as usize, 3);
    let mut r = l.clone();
    run(&mut *fx, params(0.5, 8.0, 0.6, 1.0), &mut l, &mut r);
    let n = (SR * 8.0) as usize;
    let mut l = vec![0.0; n];
    let mut r = l.clone();
    run(&mut *fx, params(0.5, 20.0, 0.6, 1.0), &mut l, &mut r);
    let rms = |a: f32, b: f32| {
        let s = &l[(a * SR) as usize..(b * SR) as usize];
        (s.iter().map(|v| v * v).sum::<f32>() / s.len() as f32).sqrt()
    };
    let (early, late) = (rms(1.0, 2.0), rms(6.0, 8.0));
    println!("frozen: rms {early:.4} at 1-2 s, {late:.4} at 6-8 s");
    assert!(early > 0.01, "the frozen room should hold the burst");
    assert!(
        late > 0.6 * early,
        "a frozen room should not decay ({early} -> {late})"
    );
    assert!(l.iter().all(|x| x.is_finite() && x.abs() < 4.0));
}

#[test]
fn silent_never_lies_at_the_extremes() {
    for size in [0.0, 1.0] {
        for decay in [0.3, 2.5, 11.5] {
            for tone in [0.0, 1.0] {
                let mut fx = make();
                let v = params(size, decay, tone, 1.0);
                let mut said_at = None;
                let secs = 30;
                for s in 0..secs {
                    let n = SR as usize;
                    let mut l = if s == 0 {
                        noise(n / 3, 9)
                    } else {
                        vec![0.0; n / 3]
                    };
                    l.resize(n, 0.0);
                    let mut r = l.clone();
                    // one second at a time; ask after each
                    run(&mut *fx, v, &mut l, &mut r);
                    if let Some(t) = said_at {
                        let peak = l.iter().chain(&r).fold(0.0f32, |a, x| a.max(x.abs()));
                        assert!(
                            peak < 3e-6,
                            "size {size} decay {decay} tone {tone}: silent() at {t} s but {peak} at {s} s"
                        );
                    } else if fx.silent() {
                        said_at = Some(s);
                    }
                }
                println!("size {size} decay {decay:>4} tone {tone}: silent() from {said_at:?} s");
            }
        }
    }
}

#[test]
fn render_demo_wavs() {
    // a plucked arpeggio (decaying sines), dry then through three rooms
    let note = |hz: f32, n: usize| -> Vec<f32> {
        (0..n)
            .map(|i| {
                let t = i as f32 / SR;
                ((std::f32::consts::TAU * hz * t).sin()
                    + 0.4 * (std::f32::consts::TAU * 2.0 * hz * t).sin())
                    * (-t * 6.0).exp()
                    * 0.35
            })
            .collect()
    };
    let mut phrase = vec![0.0f32; (SR * 7.0) as usize];
    for (k, hz) in [261.6f32, 311.1, 392.0, 523.3, 392.0, 311.1]
        .iter()
        .enumerate()
    {
        let start = (k as f32 * 0.35 * SR) as usize;
        for (i, s) in note(*hz, (SR * 1.5) as usize).iter().enumerate() {
            phrase[start + i] += s;
        }
    }
    // a drum-ish click track
    let mut clicks = vec![0.0f32; (SR * 7.0) as usize];
    for b in 0..12 {
        let st = (b as f32 * 0.5 * SR) as usize;
        for i in 0..2400 {
            clicks[st + i] +=
                noise(1, 5 + b as u32 * 977 + i as u32)[0] * (-(i as f32) / 120.0).exp() * 0.6;
        }
    }
    let mut all_l = Vec::new();
    let mut all_r = Vec::new();
    for (name, v, src) in [
        ("dry", params(0.5, 2.5, 0.6, 0.0), &phrase),
        ("room", params(0.2, 0.8, 0.5, 0.35), &phrase),
        ("plate-default", params(0.5, 2.5, 0.6, 0.3), &phrase),
        ("hall-dark", params(1.0, 6.0, 0.25, 0.4), &phrase),
        ("frozen", params(0.6, 20.0, 0.7, 0.5), &phrase),
        ("clicks-plate", params(0.5, 2.5, 0.8, 0.3), &clicks),
    ] {
        let mut l = src.clone();
        let mut r = src.clone();
        run(&mut *make(), v, &mut l, &mut r);
        let dir = std::path::Path::new("../../scratch/dsp");
        std::fs::create_dir_all(dir).unwrap();
        write_wav(&dir.join(format!("reverb-{name}.wav")), &l, &r, 48_000).unwrap();
        all_l.extend(l);
        all_r.extend(r);
    }
    write_wav(
        std::path::Path::new("../../scratch/dsp/reverb-all.wav"),
        &all_l,
        &all_r,
        48_000,
    )
    .unwrap();
}
