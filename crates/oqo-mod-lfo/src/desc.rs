use oqo_module::{
    ActionDesc, Curve, DetentDomain, Detents, Kind, ModuleDesc, PageDesc, ParamDesc, Polarity, Unit,
};

/// The tempo divisions RATE snaps to (magnetic detents), longest first.
/// "3/4" and "1/3" are fractions of a bar (3 and 4/3 beats at 4/4).
pub const DIVS: [&str; 9] = [
    "1BAR", "3/4", "1/2", "1/3", "1/4", "1/8", "1/8T", "1/16", "1/16T",
];
/// Length of each division in beats (quarter notes).
pub const DIV_BEATS: [f64; 9] = [
    4.0,
    3.0,
    2.0,
    4.0 / 3.0,
    1.0,
    0.5,
    1.0 / 3.0,
    0.25,
    1.0 / 6.0,
];
/// Half-width of a detent, as a rate ratio: a RATE within 8% (+-1.3% of the 400x strip)
/// of a division's rate at the current tempo is that division. It was 12% with 7 detents;
/// with 9, neighbours 1.33x apart (4.8% of the strip) would have left only 1% of free Hz
/// between windows, so the window shrank: now >= 2.2% free between any two, and the
/// detents cover 23% of the strip in all (was 27%). See `detent_gaps_stay_uncluttered`.
pub const CAPTURE: f32 = 1.08;
/// How far RATE may move (as a ratio) and still count as "not touched" for a locked division,
/// which is what lets a snapped rate follow tempo changes.
pub const HOLD: f32 = 1.004;
pub const SHAPES: [&str; 6] = ["SIN", "TRI", "SAW", "SQR", "S&H", "SMOOTH"];

// RATE is one log-rate strip in Hz, with magnetic detents at the tempo divisions: near one
// the LFO is locked to that division of the beat (and follows tempo changes), in between it
// is free Hz. Its mapping never changes; only the LFO's own behaviour near a detent does.
// SKEW bends the cycle (pulse width for SQR, ramp direction for TRI,
// when the step happens for SMOOTH) and does nothing to S&H.
/// The strip draws, labels and clicks these: the same tables as `snap`.
static DETENTS: Detents = Detents {
    labels: &DIVS,
    beats: &DIV_BEATS,
    capture: CAPTURE,
    domain: DetentDomain::RateHz,
};

static PARAMS: [ParamDesc; 4] = [
    ParamDesc::continuous("rate", "RATE", 0.05, 20.0, Curve::Exp, Unit::Hz, 2.0)
        .with_detents(&DETENTS),
    ParamDesc::stepped("shape", "SHAPE", &SHAPES, 0),
    ParamDesc::bipolar("skew", "SKEW", 1.0, Curve::Linear, Unit::None),
    ParamDesc::cyclic("phase", "PHASE", 360.0, Unit::Degrees),
];

static PAGES: [PageDesc; 1] = [PageDesc {
    title: "WAVE",
    params: &[0, 1, 2, 3],
}];

/// Rate in Hz of a division at a tempo.
pub fn div_hz(div: usize, bpm: f32) -> f32 {
    (bpm.max(1.0) as f64 / 60.0 / DIV_BEATS[div.min(DIV_BEATS.len() - 1)]) as f32
}

/// The division whose rate at `bpm` is within `CAPTURE` of `hz`, if any.
pub fn snap(hz: f32, bpm: f32) -> Option<usize> {
    (0..DIVS.len()).find(|&d| {
        let r = hz / div_hz(d, bpm);
        r < CAPTURE && r > 1.0 / CAPTURE
    })
}

static TELEMETRY: [&str; 13] = [
    "value", "phase", "draws", "div", "hz", "h0", "h1", "h2", "h3", "h4", "h5", "h6", "h7",
];

pub static DESC: ModuleDesc = ModuleDesc {
    about: "A slow wave that moves any knob by itself",
    id: "lfo",
    name: "LFO",
    kind: Kind::Modulator {
        polarity: Polarity::Bipolar,
        sidechain: false,
    },
    params: &PARAMS,
    pages: &PAGES,
    action: Some(ActionDesc { name: "RETRIG" }),
    presets: &[],
    telemetry: &TELEMETRY,
};

#[cfg(test)]
mod tests {
    use super::*;

    /// The detents on the strip: capture windows must not touch and must leave free Hz.
    #[test]
    fn the_strip_hint_agrees_with_the_snap() {
        let d = PARAMS[0].detents.expect("RATE declares its detents");
        for bpm in [60.0, 120.0, 150.0] {
            for hz in [0.3f32, 0.66, 1.0, 1.5, 2.0, 3.1, 4.0, 6.0, 8.0, 12.0] {
                assert_eq!(d.find(hz, bpm), snap(hz, bpm), "{hz} Hz at {bpm} bpm");
            }
        }
        assert_eq!(d.find(2.0, 120.0).map(|i| DIVS[i]), Some("1/4"));
    }

    #[test]
    fn detent_gaps_stay_uncluttered() {
        let mut ratios: Vec<f64> = DIV_BEATS.to_vec();
        ratios.sort_by(|a, b| b.partial_cmp(a).unwrap());
        let strip = (20.0f64 / 0.05).ln();
        let mut min_gap = f64::MAX;
        for w in ratios.windows(2) {
            let r = w[0] / w[1]; // rate ratio between neighbours
            min_gap = min_gap.min(r);
            // free gap between the two capture windows, as a share of the strip
            let free = (r.ln() - 2.0 * (CAPTURE as f64).ln()) / strip;
            assert!(
                free > 0.02,
                "{} -> {} leaves {:.3} of the strip",
                w[0],
                w[1],
                free
            );
        }
        assert!(min_gap >= 1.33, "{min_gap}");
        assert_eq!(DIVS.len(), DIV_BEATS.len());
        // nothing but the neighbour's own centre is snapped to a different division
        for d in 0..DIVS.len() {
            assert_eq!(snap(div_hz(d, 120.0), 120.0), Some(d));
        }
    }

    #[test]
    fn declaration_is_valid() {
        super::DESC.validate().unwrap();
    }
}
