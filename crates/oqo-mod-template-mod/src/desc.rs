use oqo_module::{ActionDesc, Curve, Kind, ModuleDesc, PageDesc, ParamDesc, Polarity, Unit};

// Params: ≤ 7-char names (a strip label), ids are forever (presets key on them),
// defaults are in PLAIN units (a stepped param's default is its index).
// Order here = the indices in `lib.rs::p`. A modulator's params are ordinary params:
// they can be motion-recorded, and a higher-numbered modulator can modulate them.
static PARAMS: [ParamDesc; 2] = [
    ParamDesc::continuous("rate", "RATE", 0.05, 20.0, Curve::Exp, Unit::Hz, 1.0),
    ParamDesc::stepped("shape", "SHAPE", &["SIN", "TRI", "SQR", "RAMP"], 0),
];

// One page of at most 4 params, each on it (the OP-1 rule; validate refuses more). Strips 1..4 left to right.
// The modulator owns all its strips; ROUTING (TARGET, DEPTH) is the host's, on shift.
static PAGES: [PageDesc; 1] = [PageDesc {
    title: "WAVE",
    params: &[0, 1],
}];

static TELEMETRY: [&str; 2] = ["value", "phase"];

pub static DESC: ModuleDesc = ModuleDesc {
    about: "TODO: one line for the picker, in plain words",
    // The id is what you type in `just module <id>` and `--mod1 <id>`.
    id: "tplmod",
    name: "TPLMOD",
    // Bipolar: values in -1..1 (the host multiplies by the DEPTH, which can be negative
    // too). Unipolar: 0..1 (an envelope, a follower).
    kind: Kind::Modulator {
        polarity: Polarity::Bipolar,
        sidechain: false,
    },
    params: &PARAMS,
    pages: &PAGES,
    // The trackpad click (Space for now) while this modulator's page is shown: `Press` and
    // `Release` arrive in `actions`; ignore a Release with no Press.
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
