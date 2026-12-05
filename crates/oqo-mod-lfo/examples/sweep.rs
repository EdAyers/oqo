//! Render a RATE sweep through the tempo detents for the ear and the eye:
//! `cargo run --release -p oqo-mod-lfo --example sweep -- scratch/lfo-tweaks`
//! writes `sweep.wav` (a 220 Hz tone whose pitch the LFO wobbles by +-7 semitones, plus a
//! click on every beat at 120 BPM; the sweep 0.5 -> 12 Hz and back, twice: first with the
//! old hard snap, then with the smooth one) and `sweep.png` (the phase of both, zoomed on
//! one snap: the hard one jumps, the smooth one glides).
use oqo_mod_lfo::{Lfo, SNAP_TAU};
use oqo_module::{Modulator, ParamBlock, ProcessCtx, Ramp, Scale, Telemetry, Transport};

const SR: f32 = 48_000.0;
const CELL: usize = 64;

/// Run the sweep; returns the audio and the per-cell (rate, phase).
fn run(tau: f32, secs: f32) -> (Vec<f32>, Vec<(f32, f32)>) {
    let mut l = Lfo::new(SR, 1).with_snap_tau(tau);
    let cells = (secs * SR) as usize / CELL;
    let (mut audio, mut ph, mut tone) = (Vec::new(), Vec::new(), 0.0f32);
    let mut prev_v = 0.0;
    let mut beat_phase = 0.0f64;
    for n in 0..cells {
        let x = if n < cells / 2 { n } else { cells - n } as f32 / (cells / 2) as f32;
        let rate = 0.5 * 24.0f32.powf(x);
        let t = Transport {
            sample_pos: 0,
            beat: n as f64 * CELL as f64 / 24_000.0,
            tempo_bpm: 120.0,
            playing: true,
            beats_per_bar: 4,
        };
        let ctx = ProcessCtx {
            frames: CELL,
            sample_rate: SR,
            transport: &t,
            scale: &Scale::MAJOR,
        };
        let ramps = [rate, 0.0, 0.0, 0.0].map(Ramp::flat);
        let mut tel = Telemetry::default();
        let v = l.process(
            &ctx,
            &ParamBlock { values: &ramps },
            &[],
            None,
            &[],
            &mut tel,
        );
        ph.push((rate, tel.words[1]));
        for i in 0..CELL {
            let v = prev_v + (v - prev_v) * (i + 1) as f32 / CELL as f32;
            tone = (tone + 220.0 * 2.0f32.powf(v * 7.0 / 12.0) / SR).fract();
            let b = beat_phase;
            beat_phase += 1.0 / 24_000.0;
            let click = if b.fract() < 0.004 {
                0.4 * (1.0 - b.fract() as f32 / 0.004)
            } else {
                0.0
            };
            audio.push(0.4 * (tone * std::f32::consts::TAU).sin() + click);
        }
        prev_v = v;
    }
    (audio, ph)
}

fn main() {
    let dir = std::env::args()
        .nth(1)
        .unwrap_or("scratch/lfo-tweaks".into());
    std::fs::create_dir_all(&dir).unwrap();
    let secs = 24.0;
    let (a0, p0) = run(0.0, secs);
    let (a1, p1) = run(SNAP_TAU, secs);
    let mut w = hound::WavWriter::create(
        format!("{dir}/sweep.wav"),
        hound::WavSpec {
            channels: 1,
            sample_rate: SR as u32,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    let gap = vec![0.0; SR as usize];
    for s in a0.iter().chain(&gap).chain(&a1) {
        w.write_sample((s.clamp(-1.0, 1.0) * 30_000.0) as i16)
            .unwrap();
    }
    w.finalize().unwrap();

    // PNG: first entry into the 1/8 detent on the way up (4 Hz +-8%), 0.5 s each side
    let at = p1.iter().position(|(r, _)| *r >= 4.0 / 1.08).unwrap();
    let (c0, c1) = (at.saturating_sub(350), at + 350);
    let (wd, ht) = (700usize, 400usize);
    let mut img = vec![255u8; wd * ht];
    let mut dot = |x: usize, y: f32, v: u8| {
        let y = ((1.0 - y) * (ht as f32 - 12.0)) as usize + 6;
        for dy in 0..2 {
            img[(y + dy).min(ht - 1) * wd + x] = v;
        }
    };
    for x in 0..wd {
        let n = c0 + x;
        if n < c1 && n < p0.len() {
            dot(x, p0[n].1, 150); // hard: light grey
            dot(x, p1[n].1, 0); // smooth: black
        }
    }
    // a vertical tick where the lock happens
    for y in 0..ht {
        img[y * wd + (at - c0)] = 120;
    }
    let f = std::fs::File::create(format!("{dir}/sweep.png")).unwrap();
    let mut enc = png::Encoder::new(std::io::BufWriter::new(f), wd as u32, ht as u32);
    enc.set_color(png::ColorType::Grayscale);
    enc.set_depth(png::BitDepth::Eight);
    enc.write_header().unwrap().write_image_data(&img).unwrap();
    println!("wrote {dir}/sweep.wav (hard {secs}s, 1s gap, smooth {secs}s) and sweep.png");
}
