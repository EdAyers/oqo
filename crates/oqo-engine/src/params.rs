//! Host-side param storage: one normalised base value per param, smoothed on
//! the base only, modulation added after (contract §3.3), mapped to plain and
//! handed to the module as a [`Ramp`] per sub-block.
//!
//! The smoothed value is evaluated once per global 64-frame cell (`advance`)
//! and each sub-block gets a slice of that cell's straight line (`slice`), so
//! what a module sees at any frame does not depend on how the host split the
//! cell around command times.

use oqo_module::{
    MAX_SWAP_PARAMS, ParamBlock, ParamDesc, ParamKind, Ramp, Smoothing, apply_mod, cyclic_delta,
};

pub struct ParamSet {
    descs: &'static [ParamDesc],
    base: Vec<f32>,
    smooth: Vec<f32>,
    modulation: Vec<f32>,
    ramps: Vec<Ramp>,
    /// Line of the current cell: value at its start / end.
    line: Vec<(f32, f32)>,
}

impl ParamSet {
    /// Storage has room for [`MAX_SWAP_PARAMS`] params whatever `descs` holds, so a
    /// set can be re-pointed at another module's params with [`ParamSet::load`]
    /// without allocating (a live swap does that on the audio thread).
    pub fn new(descs: &'static [ParamDesc]) -> Self {
        let cap = descs.len().max(MAX_SWAP_PARAMS);
        let mut s = Self {
            descs: &[],
            base: Vec::with_capacity(cap),
            smooth: Vec::with_capacity(cap),
            modulation: Vec::with_capacity(cap),
            ramps: Vec::with_capacity(cap),
            line: Vec::with_capacity(cap),
        };
        let norms: Vec<f32> = descs.iter().map(|d| d.default_norm()).collect();
        s.load(descs, &norms);
        s
    }

    /// Re-points the set at `descs` with these base values (normalised; missing ones
    /// take the default), no smoothing: value, smoothed value and the cell line all
    /// start there. Allocation-free while `descs.len() <= MAX_SWAP_PARAMS`.
    pub fn load(&mut self, descs: &'static [ParamDesc], norms: &[f32]) {
        self.descs = descs;
        self.base.clear();
        self.smooth.clear();
        self.modulation.clear();
        self.ramps.clear();
        self.line.clear();
        for (i, d) in descs.iter().enumerate() {
            let n = norms.get(i).copied().unwrap_or_else(|| d.default_norm());
            let n = if d.is_cyclic() {
                n.rem_euclid(1.0)
            } else {
                n.clamp(0.0, 1.0)
            };
            let plain = d.to_plain(n);
            self.base.push(n);
            self.smooth.push(n);
            self.modulation.push(0.0);
            self.ramps.push(Ramp::flat(plain));
            self.line.push((plain, plain));
        }
    }

    /// Holds every param where it is (the line of the current cell becomes flat):
    /// for a module that fades out and is no longer advanced.
    pub fn freeze(&mut self) {
        for (r, l) in self.ramps.iter_mut().zip(self.line.iter_mut()) {
            *l = (l.1, l.1);
            *r = Ramp::flat(l.1);
        }
    }

    pub fn descs(&self) -> &'static [ParamDesc] {
        self.descs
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

    /// Forgets all modulation (the engine re-adds it every cell).
    pub fn clear_modulation(&mut self) {
        self.modulation.iter_mut().for_each(|m| *m = 0.0);
    }

    /// Adds one modulator's contribution (normalised units; several modulators sum).
    pub fn add_modulation(&mut self, i: usize, m: f32) {
        if let Some(x) = self.modulation.get_mut(i) {
            *x += m;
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
            let from = self.line[i].1;
            // stepped values jump at the cell start; they never pass through
            // the values in between
            self.line[i] = if matches!(d.kind, ParamKind::Stepped { .. }) {
                (to, to)
            } else {
                (from, to)
            };
            self.ramps[i] = Ramp::cell_slice(self.line[i].0, self.line[i].1, 0, n, n);
        }
    }

    /// Hands out the sub-block `off..off + n` of the current cell (`len`
    /// frames, as given to `advance`). Call after `advance`, before `block`.
    pub fn slice(&mut self, off: usize, n: usize, len: usize) {
        for (r, &(c0, c1)) in self.ramps.iter_mut().zip(&self.line) {
            *r = Ramp::cell_slice(c0, c1, off, n, len);
        }
    }

    pub fn block(&self) -> ParamBlock<'_> {
        ParamBlock {
            values: &self.ramps,
        }
    }

    /// Effective plain value at the end of the current cell.
    pub fn plain(&self, i: usize) -> f32 {
        self.line[i].1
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
