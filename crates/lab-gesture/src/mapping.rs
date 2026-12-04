//! Trackpad → param mappings. Pure: feed `TouchFrame`s, read `params()`.
//! Relative variants act like endless encoders: a finger only *changes* a
//! value by the distance it moves, so there are no jumps on touch-down.

use crate::synth::{CUTOFF, DECAY, DEFAULTS, DETUNE, DRIVE, N_PARAMS, RES, VIBRATO};
use oqo_io::{Nanos, TouchFrame, TouchPhase};

/// Trackpad is 124.8 x 76.8 mm: x deltas are scaled so a mm moves the same in x and y.
pub const ASPECT: f32 = 1.625;
/// Value change per pad-height of finger travel (relative variants).
pub const DEFAULT_GAIN: f32 = 1.4;
/// After the finger count changes, ignore motion briefly (fingers land unevenly).
const SETTLE_NS: u64 = 70_000_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Variant {
    /// 1: four vertical strips, relative (encoder per strip).
    StripsRel,
    /// 2: two x/y pads (left/right halves), relative.
    PadsRel,
    /// 3: one x/y pad, finger count (1/2/3) picks the param pair.
    CountPad,
    /// 4: four vertical strips, absolute (position = value).
    StripsAbs,
    /// 5: one pad: x/y relative; pressure, pinch and twist as extra axes.
    PadPlus,
}

pub const VARIANTS: [Variant; 5] = [
    Variant::StripsRel,
    Variant::PadsRel,
    Variant::CountPad,
    Variant::StripsAbs,
    Variant::PadPlus,
];

impl Variant {
    pub fn name(self) -> &'static str {
        match self {
            Variant::StripsRel => "STRIPS rel",
            Variant::PadsRel => "PADS rel",
            Variant::CountPad => "COUNT pad",
            Variant::StripsAbs => "STRIPS abs",
            Variant::PadPlus => "PAD+ press/pinch/twist",
        }
    }
    pub fn short(self) -> &'static str {
        match self {
            Variant::StripsRel => "strips~",
            Variant::PadsRel => "pads~",
            Variant::CountPad => "count",
            Variant::StripsAbs => "strips=",
            Variant::PadPlus => "pad+",
        }
    }
    /// How many params this mapping can drive at once without a hidden layer.
    pub fn n_params(self) -> usize {
        match self {
            Variant::StripsRel | Variant::PadsRel | Variant::StripsAbs => 4,
            Variant::CountPad => 6,
            Variant::PadPlus => 5,
        }
    }
    /// Which synth param each strip / pad axis drives (display and logic share this).
    pub const STRIPS: [usize; 4] = [CUTOFF, RES, DECAY, DRIVE];
    pub const PADS: [(usize, usize); 2] = [(CUTOFF, RES), (DECAY, DRIVE)];
    pub const COUNT_PAIRS: [(usize, usize); 3] = [(CUTOFF, RES), (DECAY, DRIVE), (DETUNE, VIBRATO)];
}

#[derive(Clone, Copy, Debug)]
struct Track {
    id: u32,
    x: f32,
    y: f32,
    /// Zone chosen at touch-down (strip or pad index); not updated as the finger drifts.
    zone: usize,
}

#[derive(Clone, Debug)]
pub struct Mapper {
    pub variant: Variant,
    pub gain: f32,
    /// Raw pressure at which the pressure axis saturates.
    pub pressure_scale: f32,
    values: [f32; N_PARAMS],
    tracks: Vec<Track>,
    /// Params moved by the last frame.
    pub active: [bool; N_PARAMS],
    /// Live finger count and which count-pair is selected.
    pub fingers: usize,
    /// Smoothed 0..1 pressure of the hardest finger (PadPlus drive overlay).
    pub pressure: f32,
    /// Largest raw pressure ever seen (calibration readout).
    pub raw_pressure_max: f32,
    /// Pinch/twist reference.
    pair: Option<(f32, f32)>,
    settle_until: u64,
    last_count: usize,
}

impl Mapper {
    pub fn new(pressure_scale: f32) -> Self {
        Self {
            variant: Variant::StripsRel,
            gain: DEFAULT_GAIN,
            pressure_scale,
            values: DEFAULTS,
            tracks: Vec::new(),
            active: [false; N_PARAMS],
            fingers: 0,
            pressure: 0.0,
            raw_pressure_max: 0.0,
            pair: None,
            settle_until: 0,
            last_count: 0,
        }
    }

    pub fn set_variant(&mut self, v: Variant) {
        self.variant = v;
        self.tracks.clear();
        self.pair = None;
        self.active = [false; N_PARAMS];
    }

    pub fn reset_values(&mut self) {
        self.values = DEFAULTS;
    }

    /// Stored (encoder) values, without the pressure overlay.
    pub fn values(&self) -> [f32; N_PARAMS] {
        self.values
    }

    /// What the synth should play: stored values plus the pressure overlay on drive.
    pub fn params(&self) -> [f32; N_PARAMS] {
        let mut p = self.values;
        if self.variant == Variant::PadPlus {
            p[DRIVE] += (1.0 - p[DRIVE]) * self.pressure;
        }
        p
    }

    /// Params under a finger right now (for highlighting; steady, unlike `active`).
    pub fn held_params(&self) -> [bool; N_PARAMS] {
        let mut h = [false; N_PARAMS];
        match self.variant {
            Variant::StripsRel | Variant::StripsAbs => {
                for k in &self.tracks {
                    h[Variant::STRIPS[k.zone]] = true;
                }
            }
            Variant::PadsRel => {
                for k in &self.tracks {
                    let (a, b) = Variant::PADS[k.zone];
                    h[a] = true;
                    h[b] = true;
                }
            }
            Variant::CountPad => {
                if self.fingers > 0 {
                    let (a, b) = Variant::COUNT_PAIRS[count_pair(self.fingers)];
                    h[a] = true;
                    h[b] = true;
                }
            }
            Variant::PadPlus => {
                if self.fingers > 0 {
                    h[CUTOFF] = true;
                    h[RES] = true;
                    h[DRIVE] = self.pressure > 0.05;
                    h[DECAY] = self.fingers > 1;
                    h[DETUNE] = self.fingers > 1;
                }
            }
        }
        h
    }

    fn add(&mut self, p: usize, d: f32) {
        self.values[p] = (self.values[p] + d).clamp(0.0, 1.0);
        if d != 0.0 {
            self.active[p] = true;
        }
    }

    pub fn feed(&mut self, f: &TouchFrame) {
        self.active = [false; N_PARAMS];
        let live: Vec<_> = f
            .touches
            .iter()
            .filter(|t| t.phase != TouchPhase::Ended)
            .collect();
        self.fingers = live.len();
        let hardest = live.iter().map(|t| t.pressure).fold(0.0f32, f32::max);
        self.raw_pressure_max = self.raw_pressure_max.max(hardest);
        let p01 = (hardest / self.pressure_scale).clamp(0.0, 1.0);
        self.pressure += (p01 - self.pressure) * if p01 > self.pressure { 0.5 } else { 0.25 };
        if live.is_empty() {
            self.pressure = 0.0;
        }

        match self.variant {
            Variant::StripsRel | Variant::PadsRel | Variant::StripsAbs => {
                self.feed_zoned(&live);
            }
            Variant::CountPad | Variant::PadPlus => self.feed_centroid(f.t, &live),
        }
        if !matches!(self.variant, Variant::CountPad | Variant::PadPlus) {
            self.last_count = live.len();
        }
    }

    fn feed_zoned(&mut self, live: &[&oqo_io::Touch]) {
        let variant = self.variant;
        let mut next = Vec::with_capacity(live.len());
        for t in live {
            let prev = self.tracks.iter().find(|k| k.id == t.id).copied();
            let zone = prev.map_or_else(
                || match variant {
                    Variant::PadsRel => usize::from(t.x >= 0.5),
                    _ => ((t.x * 4.0) as usize).min(3),
                },
                |k| k.zone,
            );
            match (variant, prev) {
                (Variant::StripsAbs, _) => {
                    let v = ((t.y - 0.06) / 0.88).clamp(0.0, 1.0);
                    let p = Variant::STRIPS[zone];
                    if (self.values[p] - v).abs() > 1e-4 {
                        self.values[p] = v;
                        self.active[p] = true;
                    }
                }
                (Variant::StripsRel, Some(k)) => {
                    self.add(Variant::STRIPS[zone], (t.y - k.y) * self.gain);
                }
                (Variant::PadsRel, Some(k)) => {
                    let (px, py) = Variant::PADS[zone];
                    self.add(px, (t.x - k.x) * ASPECT * self.gain);
                    self.add(py, (t.y - k.y) * self.gain);
                }
                _ => {}
            }
            next.push(Track {
                id: t.id,
                x: t.x,
                y: t.y,
                zone,
            });
        }
        self.tracks = next;
    }

    /// One virtual finger at the centroid of all contacts.
    fn feed_centroid(&mut self, now: Nanos, live: &[&oqo_io::Touch]) {
        let n = live.len();
        if n != self.last_count {
            self.last_count = n;
            self.tracks.clear();
            self.pair = None;
            self.settle_until = now.0 + SETTLE_NS;
        }
        if n == 0 {
            return;
        }
        let cx = live.iter().map(|t| t.x).sum::<f32>() / n as f32;
        let cy = live.iter().map(|t| t.y).sum::<f32>() / n as f32;
        // Pinch (distance) and twist (angle) of the first two fingers, by id order.
        let mut two: Vec<_> = live.iter().collect();
        two.sort_by_key(|t| t.id);
        let pair_now = (n >= 2).then(|| {
            let (dx, dy) = ((two[1].x - two[0].x) * ASPECT, two[1].y - two[0].y);
            ((dx * dx + dy * dy).sqrt(), dy.atan2(dx))
        });
        let settled = now.0 >= self.settle_until;
        let prev = self.tracks.first().copied();
        let prev_pair = self.pair;
        self.tracks = vec![Track {
            id: 0,
            x: cx,
            y: cy,
            zone: 0,
        }];
        self.pair = pair_now;
        let (Some(k), true) = (prev, settled) else {
            return;
        };
        let (dx, dy) = ((cx - k.x) * ASPECT * self.gain, (cy - k.y) * self.gain);
        match self.variant {
            Variant::CountPad => {
                let (px, py) = Variant::COUNT_PAIRS[(n - 1).min(2)];
                self.add(px, dx);
                self.add(py, dy);
            }
            _ => {
                self.add(CUTOFF, dx);
                self.add(RES, dy);
                if let (Some((d1, a1)), Some((d0, a0))) = (pair_now, prev_pair) {
                    self.add(DECAY, (d1 - d0) * self.gain);
                    let mut da = a1 - a0;
                    if da > std::f32::consts::PI {
                        da -= std::f32::consts::TAU;
                    } else if da < -std::f32::consts::PI {
                        da += std::f32::consts::TAU;
                    }
                    // a quarter turn sweeps the whole range
                    self.add(DETUNE, da / std::f32::consts::FRAC_PI_2);
                }
            }
        }
    }
}

/// Which synth param a finger-count group currently drives (for display).
pub fn count_pair(fingers: usize) -> usize {
    fingers.clamp(1, 3) - 1
}

#[allow(dead_code)]
const _: usize = VIBRATO;

#[cfg(test)]
mod tests {
    use super::*;
    use oqo_io::Touch;

    fn t(id: u32, x: f32, y: f32, phase: TouchPhase) -> Touch {
        Touch {
            id,
            phase,
            x,
            y,
            pressure: 10.0,
            size: 1.0,
            angle: 0.0,
            major: 8.0,
            minor: 7.0,
        }
    }
    fn frame(ms: u64, ts: Vec<Touch>) -> TouchFrame {
        TouchFrame {
            t: Nanos(1_000_000_000 + ms * 1_000_000),
            touches: ts,
        }
    }

    #[test]
    fn strip_relative_is_an_encoder() {
        let mut m = Mapper::new(100.0);
        m.set_variant(Variant::StripsRel);
        let base = m.values();
        m.feed(&frame(0, vec![t(1, 0.62, 0.3, TouchPhase::Began)])); // strip 2 (decay)
        assert_eq!(m.values(), base, "touch-down must not jump");
        m.feed(&frame(8, vec![t(1, 0.62, 0.4, TouchPhase::Touching)]));
        assert!((m.values()[DECAY] - (base[DECAY] + 0.1 * DEFAULT_GAIN)).abs() < 1e-5);
        // drifting sideways into the next strip keeps driving strip 2
        m.feed(&frame(16, vec![t(1, 0.80, 0.5, TouchPhase::Touching)]));
        assert!((m.values()[DECAY] - (base[DECAY] + 0.2 * DEFAULT_GAIN)).abs() < 1e-5);
        assert_eq!(m.values()[DRIVE], base[DRIVE]);
    }

    #[test]
    fn strip_absolute_jumps_to_finger_height() {
        let mut m = Mapper::new(100.0);
        m.set_variant(Variant::StripsAbs);
        m.feed(&frame(0, vec![t(1, 0.1, 0.5, TouchPhase::Began)]));
        assert!((m.values()[CUTOFF] - (0.5 - 0.06) / 0.88).abs() < 1e-5);
    }

    #[test]
    fn pads_use_halves_and_both_axes() {
        let mut m = Mapper::new(100.0);
        m.set_variant(Variant::PadsRel);
        let base = m.values();
        m.feed(&frame(0, vec![t(1, 0.75, 0.5, TouchPhase::Began)]));
        m.feed(&frame(
            8,
            vec![t(1, 0.75 + 0.1, 0.5 - 0.1, TouchPhase::Touching)],
        ));
        assert!((m.values()[DECAY] - (base[DECAY] + 0.1 * ASPECT * DEFAULT_GAIN)).abs() < 1e-5);
        assert!((m.values()[DRIVE] - (base[DRIVE] - 0.1 * DEFAULT_GAIN)).abs() < 1e-5);
        assert_eq!(m.values()[CUTOFF], base[CUTOFF]);
    }

    #[test]
    fn finger_count_selects_pair_and_settles() {
        let mut m = Mapper::new(100.0);
        m.set_variant(Variant::CountPad);
        let base = m.values();
        // two fingers land 10 ms apart; the first moves while the second arrives: ignored
        m.feed(&frame(0, vec![t(1, 0.5, 0.5, TouchPhase::Began)]));
        m.feed(&frame(8, vec![t(1, 0.5, 0.52, TouchPhase::Touching)]));
        assert!(
            m.values()[CUTOFF] == base[CUTOFF],
            "inside the settle window"
        );
        m.feed(&frame(100, vec![t(1, 0.5, 0.52, TouchPhase::Touching)]));
        m.feed(&frame(108, vec![t(1, 0.5, 0.62, TouchPhase::Touching)]));
        assert!((m.values()[RES] - (base[RES] + 0.1 * DEFAULT_GAIN)).abs() < 1e-5);
        // second finger lands: pair 2 (decay/drive), no jump from the centroid shift
        m.feed(&frame(
            120,
            vec![
                t(1, 0.5, 0.62, TouchPhase::Touching),
                t(2, 0.7, 0.62, TouchPhase::Began),
            ],
        ));
        m.feed(&frame(
            130,
            vec![
                t(1, 0.5, 0.62, TouchPhase::Touching),
                t(2, 0.7, 0.62, TouchPhase::Touching),
            ],
        ));
        assert_eq!(m.values()[DECAY], base[DECAY]);
        m.feed(&frame(
            260,
            vec![
                t(1, 0.5, 0.62, TouchPhase::Touching),
                t(2, 0.7, 0.62, TouchPhase::Touching),
            ],
        ));
        m.feed(&frame(
            270,
            vec![
                t(1, 0.5, 0.72, TouchPhase::Touching),
                t(2, 0.7, 0.72, TouchPhase::Touching),
            ],
        ));
        assert!((m.values()[DRIVE] - (base[DRIVE] + 0.1 * DEFAULT_GAIN)).abs() < 1e-5);
    }

    #[test]
    fn pressure_overlays_drive_without_changing_stored_value() {
        let mut m = Mapper::new(20.0);
        m.set_variant(Variant::PadPlus);
        let base = m.values();
        let mut hard = t(1, 0.5, 0.5, TouchPhase::Began);
        hard.pressure = 40.0;
        for i in 0..10 {
            m.feed(&frame(i * 8, vec![hard]));
        }
        assert_eq!(m.values()[DRIVE], base[DRIVE]);
        assert!(m.params()[DRIVE] > 0.95);
        assert_eq!(m.raw_pressure_max, 40.0);
        m.feed(&frame(200, vec![]));
        assert_eq!(m.params()[DRIVE], base[DRIVE]);
    }

    #[test]
    fn twist_and_pinch_drive_detune_and_decay() {
        let mut m = Mapper::new(100.0);
        m.set_variant(Variant::PadPlus);
        let base = m.values();
        let two = |a: f32, r: f32| {
            vec![
                t(
                    1,
                    0.5 - r * a.cos() / ASPECT,
                    0.5 - r * a.sin(),
                    TouchPhase::Touching,
                ),
                t(
                    2,
                    0.5 + r * a.cos() / ASPECT,
                    0.5 + r * a.sin(),
                    TouchPhase::Touching,
                ),
            ]
        };
        m.feed(&frame(0, two(0.0, 0.1)));
        m.feed(&frame(200, two(0.0, 0.1)));
        m.feed(&frame(208, two(0.2, 0.1)));
        assert!(
            (m.values()[DETUNE] - (base[DETUNE] + 0.2 / std::f32::consts::FRAC_PI_2)).abs() < 1e-3
        );
        assert!((m.values()[DECAY] - base[DECAY]).abs() < 1e-3);
        m.feed(&frame(216, two(0.2, 0.15)));
        assert!(m.values()[DECAY] > base[DECAY] + 0.05);
    }
}
