//! Offline render: input log → samples → WAV, plus the measurements agents
//! use as ears (peak, RMS, NaN/denormal, onsets).

use crate::engine::Engine;
use oqo_io::{InputEvent, read_log};
use std::io::{self, BufRead};
use std::path::Path;

pub const SAMPLE_RATE: u32 = 48_000;
/// Silence after the last event so releases finish.
const TAIL_S: f64 = 0.5;

/// Render the key events of a log. Sample 0 is the first event's timestamp;
/// each key lands on `round((t - t0) * sr)`. `block` only affects how the
/// buffer is chunked (output must not depend on it).
pub fn render(events: &[InputEvent], sr: u32, block: usize) -> Vec<f32> {
    let keys: Vec<_> = events
        .iter()
        .filter_map(|e| match e {
            InputEvent::Key(k) => Some(*k),
            _ => None,
        })
        .collect();
    let Some(first) = keys.first() else {
        return Vec::new();
    };
    let t0 = first.t.0;
    let to_sample = |t: u64| ((t - t0) as f64 * sr as f64 / 1e9).round() as u64;
    let last = keys.last().map_or(0, |k| to_sample(k.t.0));
    let total = last + (TAIL_S * sr as f64) as u64;
    let mut engine = Engine::new(sr);
    let mut out = vec![0.0f32; total as usize];
    let mut next = 0;
    for chunk in out.chunks_mut(block) {
        let end = engine.pos + chunk.len() as u64;
        while next < keys.len() && to_sample(keys[next].t.0) < end {
            engine.push(to_sample(keys[next].t.0), keys[next].key, keys[next].down);
            next += 1;
        }
        engine.render(chunk);
    }
    out
}

pub fn render_log(r: impl BufRead, sr: u32) -> io::Result<Vec<f32>> {
    let events: Vec<_> = read_log(r)?.collect::<io::Result<_>>()?;
    Ok(render(&events, sr, 256))
}

pub fn write_wav(path: &Path, samples: &[f32], sr: u32) -> Result<(), hound::Error> {
    let spec = hound::WavSpec {
        channels: 1,
        sample_rate: sr,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(path, spec)?;
    for &s in samples {
        w.write_sample(s)?;
    }
    w.finalize()
}

pub fn read_wav(path: &Path) -> Result<(Vec<f32>, u32), hound::Error> {
    let mut r = hound::WavReader::open(path)?;
    let spec = r.spec();
    let samples = match spec.sample_format {
        hound::SampleFormat::Float => r.samples::<f32>().collect::<Result<Vec<_>, _>>()?,
        hound::SampleFormat::Int => {
            let scale = (1i64 << (spec.bits_per_sample - 1)) as f32;
            r.samples::<i32>()
                .map(|s| s.map(|v| v as f32 / scale))
                .collect::<Result<Vec<_>, _>>()?
        }
    };
    // first channel only
    let ch = spec.channels as usize;
    Ok((samples.into_iter().step_by(ch).collect(), spec.sample_rate))
}

#[derive(Debug)]
pub struct Stats {
    pub samples: usize,
    pub peak: f32,
    pub rms: f32,
    pub nan: usize,
    pub denormal: usize,
}

pub fn stats(x: &[f32]) -> Stats {
    let mut s = Stats {
        samples: x.len(),
        peak: 0.0,
        rms: 0.0,
        nan: 0,
        denormal: 0,
    };
    let mut sum = 0.0f64;
    for &v in x {
        if !v.is_finite() {
            s.nan += 1;
            continue;
        }
        if v != 0.0 && v.is_subnormal() {
            s.denormal += 1;
        }
        s.peak = s.peak.max(v.abs());
        sum += (v as f64) * (v as f64);
    }
    s.rms = (sum / x.len().max(1) as f64).sqrt() as f32;
    s
}

/// Sample indices where the signal rises above `thresh` after at least
/// `quiet_s` of staying below it.
pub fn onsets(x: &[f32], sr: u32, thresh: f32, quiet_s: f32) -> Vec<usize> {
    let quiet = (quiet_s * sr as f32) as usize;
    let mut out = Vec::new();
    let mut below = quiet; // start "silent"
    for (i, &v) in x.iter().enumerate() {
        if v.abs() > thresh {
            if below >= quiet {
                out.push(i);
            }
            below = 0;
        } else {
            below = below.saturating_add(1);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use oqo_io::{Key, KeyEvent, LogWriter, Nanos};

    const T0: u64 = 987_654_321_000; // arbitrary non-zero host time

    fn key(ms: f64, k: Key, down: bool) -> InputEvent {
        InputEvent::Key(KeyEvent {
            t: Nanos(T0 + (ms * 1e6) as u64),
            key: k,
            down,
        })
    }

    fn log() -> Vec<InputEvent> {
        vec![
            key(0.0, Key::A, true),
            key(100.0, Key::A, false),
            key(400.0, Key::S, true),
            key(500.3, Key::S, false),
            key(900.0, Key::D, true),
            key(1000.0, Key::D, false),
            key(1000.0, Key::K, true), // overlapping into the tail
        ]
    }

    #[test]
    fn onsets_match_key_times_and_signal_is_sane() {
        let sr = SAMPLE_RATE;
        let out = render(&log(), sr, 256);
        let st = stats(&out);
        assert_eq!(st.nan, 0);
        assert_eq!(st.denormal, 0);
        assert!(st.peak > 0.05 && st.peak < 0.9, "peak {}", st.peak);
        // onsets within 1 ms of the key-down times (2 ms attack, thresh is low)
        let got = onsets(&out, sr, 0.003, 0.05);
        let want_ms = [0.0, 400.0, 900.0, 1000.0 + 0.0];
        // K starts right as D releases, so it is not a new onset after silence.
        assert_eq!(got.len(), 3, "onsets {got:?}");
        for (g, w) in got.iter().zip(want_ms) {
            let ms = *g as f64 * 1000.0 / sr as f64;
            assert!((ms - w).abs() < 1.0, "onset at {ms} ms, want {w} ms");
        }
    }

    #[test]
    fn silence_before_first_key_is_exact_and_tail_decays() {
        let sr = SAMPLE_RATE;
        let out = render(&log(), sr, 64);
        let last = &out[out.len() - 100..];
        assert!(last.iter().all(|s| s.abs() < 0.2));
        // sample-exact placement: the first key sounds from sample 0, and a
        // key at +400ms has silence up to exactly sample 19200.
        let s400 = (0.4 * sr as f64) as usize;
        assert!(out[s400 - 1000..s400].iter().all(|s| s.abs() < 1e-3));
        assert!(out[s400 + 200..s400 + 300].iter().any(|s| s.abs() > 0.01));
    }

    #[test]
    fn output_independent_of_block_size() {
        let a = render(&log(), SAMPLE_RATE, 1);
        let b = render(&log(), SAMPLE_RATE, 480);
        let c = render(&log(), SAMPLE_RATE, 4096);
        assert_eq!(a, b);
        assert_eq!(b, c);
    }

    #[test]
    fn renders_from_jsonl_and_round_trips_wav() {
        let mut w = LogWriter::new(Vec::new()).unwrap();
        for e in log() {
            w.write(&e).unwrap();
        }
        let bytes = w.into_inner();
        let out = render_log(&bytes[..], SAMPLE_RATE).unwrap();
        assert_eq!(out, render(&log(), SAMPLE_RATE, 256));

        let path = std::env::temp_dir().join("lab-audio-test.wav");
        write_wav(&path, &out, SAMPLE_RATE).unwrap();
        let (back, sr) = read_wav(&path).unwrap();
        assert_eq!(sr, SAMPLE_RATE);
        assert_eq!(back, out);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn engine_render_does_not_allocate() {
        let mut e = Engine::new(SAMPLE_RATE);
        let mut buf = [0.0f32; 64];
        assert_no_alloc::assert_no_alloc(|| {
            e.push(10, Key::A, true);
            e.push(5, Key::S, true);
            e.push(100, Key::A, false);
            for _ in 0..50 {
                e.render(&mut buf);
            }
        });
    }
}
