//! The agent's ears: WAV I/O and measurements (peak, RMS, NaN/denormal,
//! onsets, spectral centroid). No bit-exact goldens: compare with tolerances.

use std::path::Path;

pub fn write_wav(path: &Path, l: &[f32], r: &[f32], sr: u32) -> Result<(), hound::Error> {
    let spec = hound::WavSpec {
        channels: 2,
        sample_rate: sr,
        bits_per_sample: 32,
        sample_format: hound::SampleFormat::Float,
    };
    let mut w = hound::WavWriter::create(path, spec)?;
    for (a, b) in l.iter().zip(r) {
        w.write_sample(*a)?;
        w.write_sample(*b)?;
    }
    w.finalize()
}

/// Reads a WAV as `(left, sample rate)` (first channel).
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
    Ok((
        samples
            .into_iter()
            .step_by(spec.channels as usize)
            .collect(),
        spec.sample_rate,
    ))
}

#[derive(Debug, Clone, Copy)]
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

pub fn rms(x: &[f32]) -> f32 {
    stats(x).rms
}

/// Sample indices where the signal rises above `thresh` after at least
/// `quiet_s` below it.
pub fn onsets(x: &[f32], sr: u32, thresh: f32, quiet_s: f32) -> Vec<usize> {
    let quiet = (quiet_s * sr as f32) as usize;
    let mut out = Vec::new();
    let mut below = quiet;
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

/// Fundamental period by autocorrelation within `[min_hz, max_hz]` → Hz.
pub fn pitch_hz(x: &[f32], sr: u32, min_hz: f32, max_hz: f32) -> f32 {
    let (lo, hi) = ((sr as f32 / max_hz) as usize, (sr as f32 / min_hz) as usize);
    let n = x.len().saturating_sub(hi);
    let ac = |l: usize| (0..n).map(|i| x[i] * x[i + l]).sum::<f32>();
    let best = (lo..=hi)
        .max_by(|&a, &b| ac(a).total_cmp(&ac(b)))
        .unwrap_or(lo);
    sr as f32 / best as f32
}

/// "Brightness": RMS of the first difference over RMS (higher = more highs).
pub fn brightness(x: &[f32]) -> f32 {
    let d: f32 = x.windows(2).map(|w| (w[1] - w[0]).powi(2)).sum();
    let e: f32 = x.iter().map(|v| v * v).sum();
    (d / e.max(1e-12)).sqrt()
}
