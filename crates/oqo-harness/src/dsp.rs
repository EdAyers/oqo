//! Measurements the checks compare (no goldens: always ratios/thresholds).

/// In-place radix-2 FFT (`re.len()` a power of two).
fn fft(re: &mut [f64], im: &mut [f64]) {
    let n = re.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j ^= bit;
        if i < j {
            re.swap(i, j);
            im.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = -std::f64::consts::TAU / len as f64;
        for s in (0..n).step_by(len) {
            for k in 0..len / 2 {
                let (wr, wi) = ((ang * k as f64).cos(), (ang * k as f64).sin());
                let (a, b) = (s + k, s + k + len / 2);
                let (tr, ti) = (re[b] * wr - im[b] * wi, re[b] * wi + im[b] * wr);
                re[b] = re[a] - tr;
                im[b] = im[a] - ti;
                re[a] += tr;
                im[a] += ti;
            }
        }
        len <<= 1;
    }
}

/// Spectral centroid in Hz of (up to) the first 4096 samples of `x` (Hann window).
pub fn centroid_hz(x: &[f32], sr: f32) -> f32 {
    const N: usize = 4096;
    let mut re = vec![0.0f64; N];
    let mut im = vec![0.0f64; N];
    for (i, v) in x.iter().take(N).enumerate() {
        let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / N as f64).cos();
        re[i] = *v as f64 * w;
    }
    fft(&mut re, &mut im);
    let (mut num, mut den) = (0.0, 0.0);
    for k in 1..N / 2 {
        let m = (re[k] * re[k] + im[k] * im[k]).sqrt();
        num += m * k as f64;
        den += m;
    }
    if den < 1e-12 {
        return 0.0;
    }
    (num / den * sr as f64 / N as f64) as f32
}

pub fn rms(x: &[f32]) -> f32 {
    if x.is_empty() {
        return 0.0;
    }
    (x.iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / x.len() as f64).sqrt() as f32
}

pub fn db(x: f32) -> f32 {
    20.0 * x.max(1e-6).log10()
}

/// Best autocorrelation lag in `lo..=hi` over the first `n` products, refined to a
/// fraction of a sample by parabolic interpolation (0 if the window is too short).
fn best_lag(x: &[f32], lo: usize, hi: usize, n: usize) -> f32 {
    if x.len() < hi + n + 1 || n < 64 || lo < 2 || lo > hi {
        return 0.0;
    }
    let ac: Vec<f32> = (lo - 1..=hi + 1)
        .map(|l| (0..n).map(|i| x[i] * x[i + l]).sum::<f32>())
        .collect();
    let top = ac.iter().cloned().fold(f32::MIN, f32::max);
    if top <= 0.0 {
        return 0.0;
    }
    // first local peak within 85% of the best: avoids picking a multiple of the period
    let k = (1..ac.len() - 1)
        .find(|&k| ac[k] >= 0.85 * top && ac[k] >= ac[k - 1] && ac[k] >= ac[k + 1])
        .unwrap_or(1);
    let (y0, y1, y2) = (ac[k - 1], ac[k], ac[k + 1]);
    let d = y0 - 2.0 * y1 + y2;
    let frac = if d.abs() > 1e-12 {
        0.5 * (y0 - y2) / d
    } else {
        0.0
    };
    (lo - 1 + k) as f32 + frac.clamp(-1.0, 1.0)
}

/// Fundamental by autocorrelation in 30..4000 Hz.
pub fn pitch_hz(x: &[f32], sr: f32) -> f32 {
    let (lo, hi) = ((sr / 4000.0) as usize, (sr / 30.0) as usize);
    let n = x.len().saturating_sub(hi + 1).min(2048);
    let l = best_lag(x, lo, hi, n);
    if l <= 0.0 { 0.0 } else { sr / l }
}

/// How far the pitch wanders over `x` in cents (vibrato, drift).
pub fn wander_cents(x: &[f32], sr: f32) -> f32 {
    let f0 = pitch_hz(&x[..x.len().min(6144)], sr);
    if f0 <= 0.0 {
        return 0.0;
    }
    let l0 = sr / f0;
    let (lo, hi) = ((l0 * 0.7) as usize, (l0 * 1.4) as usize + 1);
    // about 2400 products, a whole number of periods, so the correlation has no bias
    let n = (l0 * (2400.0 / l0).round().max(2.0)) as usize;
    let win = n + hi + 1;
    let mut cents = Vec::new();
    let mut st = 0;
    while st + win <= x.len() {
        let l = best_lag(&x[st..st + win], lo, hi, n);
        if l > 0.0 {
            cents.push(1200.0 * (l0 / l).log2());
        }
        st += 1200;
    }
    let mx = cents.iter().cloned().fold(f32::MIN, f32::max);
    let mn = cents.iter().cloned().fold(f32::MAX, f32::min);
    if cents.len() < 2 { 0.0 } else { mx - mn }
}

/// Mean absolute deviation of 10 ms window RMS over its mean (beating, tremolo).
pub fn wobble(x: &[f32], sr: f32) -> f32 {
    let w = (sr * 0.01) as usize;
    let v: Vec<f32> = x.chunks(w).filter(|c| c.len() == w).map(rms).collect();
    if v.is_empty() {
        return 0.0;
    }
    let m = v.iter().sum::<f32>() / v.len() as f32;
    if m < 1e-6 {
        return 0.0;
    }
    v.iter().map(|a| (a - m).abs()).sum::<f32>() / v.len() as f32 / m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(f: f32, n: usize) -> Vec<f32> {
        (0..n)
            .map(|i| (std::f32::consts::TAU * f * i as f32 / 48000.0).sin())
            .collect()
    }

    #[test]
    fn centroid_of_a_sine_is_its_frequency() {
        let c = centroid_hz(&sine(1000.0, 4096), 48000.0);
        assert!((c - 1000.0).abs() < 30.0, "{c}");
    }

    #[test]
    fn pitch_and_wander() {
        let p = pitch_hz(&sine(220.0, 4096), 48000.0);
        assert!((p - 220.0).abs() < 4.0, "{p}");
        assert!(wander_cents(&sine(220.0, 24000), 48000.0) < 6.0);
        // a sweep 200 -> 240 Hz wanders by ~3 semitones
        let mut ph = 0.0f32;
        let x: Vec<f32> = (0..48000)
            .map(|i| {
                ph += std::f32::consts::TAU * (200.0 + 40.0 * i as f32 / 48000.0) / 48000.0;
                ph.sin()
            })
            .collect();
        assert!(wander_cents(&x, 48000.0) > 100.0);
    }
}
