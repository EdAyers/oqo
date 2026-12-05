use oqo_module::{ActionDesc, Curve, Kind, ModuleDesc, PageDesc, ParamDesc, Polarity, Unit};

pub const SYNCS: [&str; 8] = ["FREE", "1BAR", "1/2", "1/4", "1/8", "1/8T", "1/16", "1/16T"];
/// Length of each SYNC choice in beats (quarter notes); index 0 (FREE) is unused.
pub const SYNC_BEATS: [f64; 8] = [0.0, 4.0, 2.0, 1.0, 0.5, 1.0 / 3.0, 0.25, 1.0 / 6.0];
pub const SHAPES: [&str; 6] = ["SIN", "TRI", "SAW", "SQR", "S&H", "SMOOTH"];

// RATE only matters while SYNC is FREE (documentation, not a dependency: RATE keeps its
// mapping either way). SKEW bends the cycle (pulse width for SQR, ramp direction for TRI,
// when the step happens for SMOOTH) and does nothing to S&H.
static PARAMS: [ParamDesc; 5] = [
    ParamDesc::continuous("rate", "RATE", 0.05, 20.0, Curve::Exp, Unit::Hz, 2.0),
    ParamDesc::stepped("sync", "SYNC", &SYNCS, 0),
    ParamDesc::stepped("shape", "SHAPE", &SHAPES, 0),
    ParamDesc::bipolar("skew", "SKEW", 1.0, Curve::Linear, Unit::None),
    ParamDesc::cyclic("phase", "PHASE", 360.0, Unit::Degrees),
];

static PAGES: [PageDesc; 2] = [
    PageDesc {
        title: "WAVE",
        params: &[0, 1, 2, 3],
    },
    PageDesc {
        title: "PHASE",
        params: &[4],
    },
];

static TELEMETRY: [&str; 11] = [
    "value", "phase", "draws", "h0", "h1", "h2", "h3", "h4", "h5", "h6", "h7",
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
