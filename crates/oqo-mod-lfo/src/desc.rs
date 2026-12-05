use oqo_module::{ActionDesc, Curve, Kind, ModuleDesc, PageDesc, ParamDesc, Polarity, Unit};

/// The tempo divisions RATE snaps to (magnetic detents), longest first.
pub const DIVS: [&str; 7] = ["1BAR", "1/2", "1/4", "1/8", "1/8T", "1/16", "1/16T"];
/// Length of each division in beats (quarter notes).
pub const DIV_BEATS: [f64; 7] = [4.0, 2.0, 1.0, 0.5, 1.0 / 3.0, 0.25, 1.0 / 6.0];
/// Half-width of a detent, as a rate ratio: a RATE within 12% (about 2 semitones of rate,
/// ~4% of the strip) of a division's rate at the current tempo is that division. The
/// neighbouring divisions are at least 1.33x apart, so the windows never touch.
pub const CAPTURE: f32 = 1.12;
/// How far RATE may move (as a ratio) and still count as "not touched" for a locked division,
/// which is what lets a snapped rate follow tempo changes.
pub const HOLD: f32 = 1.004;
pub const SHAPES: [&str; 6] = ["SIN", "TRI", "SAW", "SQR", "S&H", "SMOOTH"];

// RATE is one log-rate strip in Hz, with magnetic detents at the tempo divisions: near one
// the LFO is locked to that division of the beat (and follows tempo changes), in between it
// is free Hz. Its mapping never changes; only the LFO's own behaviour near a detent does.
// SKEW bends the cycle (pulse width for SQR, ramp direction for TRI,
// when the step happens for SMOOTH) and does nothing to S&H.
static PARAMS: [ParamDesc; 4] = [
    ParamDesc::continuous("rate", "RATE", 0.05, 20.0, Curve::Exp, Unit::Hz, 2.0),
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
    #[test]
    fn declaration_is_valid() {
        super::DESC.validate().unwrap();
    }
}
