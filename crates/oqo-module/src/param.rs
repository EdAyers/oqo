//! Param descriptors and the host's normalised ↔ plain mapping.
//!
//! The host stores every param as ONE normalised `f32` in `0..=1` (cyclic
//! params: `[0, 1)` and wrapping). Modules never see the normalised value:
//! they receive *plain* values (Hz, seconds, an index…) after the host has
//! added modulation, smoothed and mapped. See `docs/modules.md` §Params.

/// Longest param name the screen column can show (a strip column is ~7 cells).
pub const MAX_NAME: usize = 7;

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Curve {
    Linear,
    /// Exponential between `min` and `max` (both > 0): equal strip travel = equal ratio.
    Exp,
    /// `min + (max-min) * x^k` (k > 1 puts resolution at the low end).
    Pow(f32),
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum ParamKind {
    /// `min..=max` along a curve.
    Continuous { min: f32, max: f32, curve: Curve },
    /// `-range..=+range`, normalised 0.5 is exactly 0 (centre detent).
    Bipolar { range: f32, curve: Curve },
    /// Wraps: plain value in `[0, period)`. No ends: surface uses relative motion.
    Cyclic { period: f32 },
    /// `labels.len()` discrete choices. Plain value is the index.
    Stepped { labels: &'static [&'static str] },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Unit {
    None,
    Hz,
    Seconds,
    Semitones,
    Cents,
    Db,
    Percent,
    /// Multiplier, shown as `3x`.
    Ratio,
    Beats,
    /// Beats per minute, shown as `120bpm`.
    Bpm,
    /// Angle in degrees, shown as `90deg`.
    Degrees,
}

#[derive(Clone, Copy, Debug, PartialEq)]
#[non_exhaustive]
pub enum Smoothing {
    /// One-pole on the *base* value, time constant in ms.
    Ms(f32),
    /// Applied at the next sub-block boundary, no ramp (stepped params, triggers).
    Snap,
}

#[derive(Clone, Copy, Debug)]
pub struct ParamDesc {
    /// Stable identifier used by presets, saved projects and motion lanes.
    /// Renaming it breaks old data; `name` is free to change.
    pub id: &'static str,
    /// Screen label, at most [`MAX_NAME`] chars, upper case by convention.
    pub name: &'static str,
    pub kind: ParamKind,
    pub unit: Unit,
    /// In PLAIN units (what the author thinks in); for stepped, the index.
    pub default: f32,
    pub smoothing: Smoothing,
    /// May a modulator target this param? (stepped: false by default)
    pub modulatable: bool,
}

impl ParamDesc {
    pub const fn continuous(
        id: &'static str,
        name: &'static str,
        min: f32,
        max: f32,
        curve: Curve,
        unit: Unit,
        default: f32,
    ) -> Self {
        Self {
            id,
            name,
            kind: ParamKind::Continuous { min, max, curve },
            unit,
            default,
            smoothing: Smoothing::Ms(5.0),
            modulatable: true,
        }
    }
    pub const fn bipolar(
        id: &'static str,
        name: &'static str,
        range: f32,
        curve: Curve,
        unit: Unit,
    ) -> Self {
        Self {
            id,
            name,
            kind: ParamKind::Bipolar { range, curve },
            unit,
            default: 0.0,
            smoothing: Smoothing::Ms(5.0),
            modulatable: true,
        }
    }
    pub const fn cyclic(id: &'static str, name: &'static str, period: f32, unit: Unit) -> Self {
        Self {
            id,
            name,
            kind: ParamKind::Cyclic { period },
            unit,
            default: 0.0,
            smoothing: Smoothing::Ms(5.0),
            modulatable: true,
        }
    }
    pub const fn stepped(
        id: &'static str,
        name: &'static str,
        labels: &'static [&'static str],
        default: usize,
    ) -> Self {
        Self {
            id,
            name,
            kind: ParamKind::Stepped { labels },
            unit: Unit::None,
            default: default as f32,
            smoothing: Smoothing::Snap,
            modulatable: false,
        }
    }
    pub const fn with_smoothing(mut self, s: Smoothing) -> Self {
        self.smoothing = s;
        self
    }
    pub const fn with_modulatable(mut self, m: bool) -> Self {
        self.modulatable = m;
        self
    }

    /// Normalised `0..=1` → plain.
    pub fn to_plain(&self, x: f32) -> f32 {
        match self.kind {
            ParamKind::Continuous { min, max, curve } => {
                curve_map(x.clamp(0.0, 1.0), min, max, curve)
            }
            ParamKind::Bipolar { range, curve } => {
                let s = x.clamp(0.0, 1.0) * 2.0 - 1.0;
                s.signum() * curve_map(s.abs(), 0.0, range, curve_for_bipolar(curve))
            }
            ParamKind::Cyclic { period } => x.rem_euclid(1.0) * period,
            ParamKind::Stepped { labels } => {
                let n = labels.len().max(1);
                (x.clamp(0.0, 1.0) * (n - 1) as f32).round()
            }
        }
    }

    /// Plain → normalised (inverse of [`to_plain`](Self::to_plain)).
    pub fn to_norm(&self, p: f32) -> f32 {
        match self.kind {
            ParamKind::Continuous { min, max, curve } => {
                curve_unmap(p, min, max, curve).clamp(0.0, 1.0)
            }
            ParamKind::Bipolar { range, curve } => {
                let m = curve_unmap(p.abs().min(range), 0.0, range, curve_for_bipolar(curve));
                (p.signum() * m * 0.5 + 0.5).clamp(0.0, 1.0)
            }
            ParamKind::Cyclic { period } => (p / period).rem_euclid(1.0),
            ParamKind::Stepped { labels } => {
                let n = labels.len().max(2);
                (p / (n - 1) as f32).clamp(0.0, 1.0)
            }
        }
    }

    pub fn default_norm(&self) -> f32 {
        self.to_norm(self.default)
    }

    pub fn is_cyclic(&self) -> bool {
        matches!(self.kind, ParamKind::Cyclic { .. })
    }
}

// A bipolar Exp curve makes no sense through zero; treat it as Linear.
fn curve_for_bipolar(c: Curve) -> Curve {
    if c == Curve::Exp { Curve::Linear } else { c }
}

fn curve_map(x: f32, min: f32, max: f32, c: Curve) -> f32 {
    match c {
        Curve::Linear => min + (max - min) * x,
        Curve::Exp => min * (max / min).powf(x),
        Curve::Pow(k) => min + (max - min) * x.powf(k),
    }
}

fn curve_unmap(p: f32, min: f32, max: f32, c: Curve) -> f32 {
    match c {
        Curve::Linear => (p - min) / (max - min),
        Curve::Exp => (p / min).ln() / (max / min).ln(),
        Curve::Pow(k) => ((p - min) / (max - min)).max(0.0).powf(1.0 / k),
    }
}

/// Host-side combination of base value and modulation, in the normalised
/// domain: clamp, except cyclic params which wrap.
pub fn apply_mod(desc: &ParamDesc, base: f32, modulation: f32) -> f32 {
    if !desc.modulatable {
        return base;
    }
    let x = base + modulation;
    if desc.is_cyclic() {
        x.rem_euclid(1.0)
    } else {
        x.clamp(0.0, 1.0)
    }
}

/// Smoothing a cyclic param must take the short way round (0.95 → 0.05 moves
/// +0.1, not -0.9). Returns the signed shortest delta in `-0.5..=0.5`.
pub fn cyclic_delta(from: f32, to: f32) -> f32 {
    let d = (to - from).rem_euclid(1.0);
    if d > 0.5 { d - 1.0 } else { d }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CUT: ParamDesc = ParamDesc::continuous(
        "cutoff",
        "CUTOFF",
        90.0,
        13000.0,
        Curve::Exp,
        Unit::Hz,
        1000.0,
    );
    const FINE: ParamDesc = ParamDesc::bipolar("fine", "FINE", 50.0, Curve::Linear, Unit::Cents);
    const PH: ParamDesc = ParamDesc::cyclic("phase", "PHASE", 360.0, Unit::None);
    const SH: ParamDesc = ParamDesc::stepped("shape", "SHAPE", &["SIN", "TRI", "SAW", "SQR"], 0);

    #[test]
    fn round_trips() {
        for d in [CUT, FINE, PH, SH] {
            for i in 0..=10 {
                let x = i as f32 / 10.0;
                let x = if d.is_cyclic() { x.min(0.99) } else { x };
                let back = d.to_norm(d.to_plain(x));
                let tol = if matches!(d.kind, ParamKind::Stepped { .. }) {
                    0.34
                } else {
                    1e-4
                };
                assert!((back - x).abs() <= tol, "{} {x} -> {back}", d.id);
            }
        }
    }

    #[test]
    fn endpoints_and_centre() {
        assert!((CUT.to_plain(0.0) - 90.0).abs() < 1e-3);
        assert!((CUT.to_plain(1.0) - 13000.0).abs() < 1.0);
        assert_eq!(FINE.to_plain(0.5), 0.0);
        assert!((FINE.to_plain(1.0) - 50.0).abs() < 1e-4);
        assert_eq!(SH.to_plain(1.0), 3.0);
        assert!((CUT.default_norm() - CUT.to_norm(1000.0)).abs() < 1e-6);
    }

    #[test]
    fn modulation_clamps_or_wraps() {
        assert_eq!(apply_mod(&CUT, 0.9, 0.5), 1.0);
        assert!((apply_mod(&PH, 0.9, 0.2) - 0.1).abs() < 1e-6);
        assert_eq!(apply_mod(&SH, 0.3, 0.5), 0.3); // stepped: not modulatable
        assert!((cyclic_delta(0.95, 0.05) - 0.1).abs() < 1e-6);
    }
}
