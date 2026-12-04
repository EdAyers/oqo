//! Host-side param storage: one normalised base value per param, smoothed on
//! the base only, modulation added after (contract §3.3), mapped to plain and
//! handed to the module as a [`Ramp`] per sub-block.

use oqo_module::{ParamBlock, ParamDesc, ParamKind, Ramp, Smoothing, apply_mod, cyclic_delta};

pub struct ParamSet {
    descs: &'static [ParamDesc],
    base: Vec<f32>,
    smooth: Vec<f32>,
    modulation: Vec<f32>,
    ramps: Vec<Ramp>,
}

impl ParamSet {
    pub fn new(descs: &'static [ParamDesc]) -> Self {
        let base: Vec<f32> = descs.iter().map(|d| d.default_norm()).collect();
        let ramps = descs
            .iter()
            .map(|d| Ramp {
                from: d.default,
                to: d.default,
            })
            .collect();
        Self {
            descs,
            smooth: base.clone(),
            modulation: vec![0.0; descs.len()],
            base,
            ramps,
        }
    }

    pub fn len(&self) -> usize {
        self.descs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.descs.is_empty()
    }

    pub fn desc(&self, i: usize) -> &ParamDesc {
        &self.descs[i]
    }

    pub fn base(&self, i: usize) -> f32 {
        self.base[i]
    }

    /// Sets the base value (normalised). Out-of-range indices are ignored.
    pub fn set_norm(&mut self, i: usize, norm: f32) {
        if let (Some(b), Some(d)) = (self.base.get_mut(i), self.descs.get(i)) {
            *b = if d.is_cyclic() {
                norm.rem_euclid(1.0)
            } else {
                norm.clamp(0.0, 1.0)
            };
        }
    }

    /// Modulator output for this param (normalised units, added after smoothing).
    pub fn set_modulation(&mut self, i: usize, m: f32) {
        if let Some(x) = self.modulation.get_mut(i) {
            *x = m;
        }
    }

    /// Moves to the next sub-block of `n` frames: smooth, add modulation, map.
    /// The one-pole is evaluated over `n` frames at once (`1 - e^(-n/τ)`), so
    /// smoothing does not depend on how a stretch of audio is split.
    pub fn advance(&mut self, n: usize, sample_rate: f32) {
        for i in 0..self.descs.len() {
            let d = &self.descs[i];
            match d.smoothing {
                Smoothing::Ms(ms) if !matches!(d.kind, ParamKind::Stepped { .. }) => {
                    let a = 1.0 - (-(n as f32) / (ms * 0.001 * sample_rate).max(1.0)).exp();
                    if d.is_cyclic() {
                        self.smooth[i] = (self.smooth[i]
                            + cyclic_delta(self.smooth[i], self.base[i]) * a)
                            .rem_euclid(1.0);
                    } else {
                        self.smooth[i] += (self.base[i] - self.smooth[i]) * a;
                    }
                }
                _ => self.smooth[i] = self.base[i],
            }
            let eff = apply_mod(d, self.smooth[i], self.modulation[i]);
            let to = d.to_plain(eff);
            self.ramps[i] = Ramp {
                from: self.ramps[i].to,
                to,
            };
        }
    }

    pub fn block(&self) -> ParamBlock<'_> {
        ParamBlock {
            values: &self.ramps,
        }
    }

    /// Effective plain values (end of the last sub-block).
    pub fn plain(&self, i: usize) -> f32 {
        self.ramps[i].to
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use oqo_module::{Curve, Unit};

    static D: [ParamDesc; 2] = [
        ParamDesc::continuous("a", "A", 0.0, 10.0, Curve::Linear, Unit::None, 0.0),
        ParamDesc::cyclic("p", "P", 360.0, Unit::None),
    ];

    #[test]
    fn smoothing_is_split_invariant() {
        let run = |splits: &[usize]| {
            let mut p = ParamSet::new(&D);
            p.set_norm(0, 1.0);
            for &n in splits {
                p.advance(n, 48_000.0);
            }
            p.plain(0)
        };
        let a = run(&[64; 10]);
        let b = run(&[640]);
        let c = run(&[1; 640]);
        assert!((a - b).abs() < 1e-4 && (a - c).abs() < 1e-4, "{a} {b} {c}");
        assert!(a > 0.0 && a < 10.0);
    }

    #[test]
    fn cyclic_takes_the_short_way() {
        let mut p = ParamSet::new(&D);
        p.set_norm(1, 0.95);
        for _ in 0..2000 {
            p.advance(64, 48_000.0);
        }
        p.set_norm(1, 0.05);
        p.advance(64, 48_000.0);
        // moved forward through 0, not back down through 0.5
        let v = p.plain(1);
        assert!(v > 340.0 || v < 40.0, "{v}");
    }
}
