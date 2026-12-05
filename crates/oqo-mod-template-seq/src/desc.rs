use oqo_module::{Curve, Kind, ModuleDesc, PageDesc, ParamDesc, Unit};

/// Scale degrees above the key (`None` = no second note); the label table and
/// this table are kept side by side, in the same order.
pub const INTERVALS: [Option<i16>; 4] = [None, Some(2), Some(4), Some(7)];

// Params: ≤ 7-char names (a strip label), ids are forever (presets key on them),
// defaults are in PLAIN units (a stepped param's default is its index).
// Order here = the indices in `lib.rs::p`.
static PARAMS: [ParamDesc; 2] = [
    ParamDesc::stepped("interval", "INTVL", &["OFF", "3RD", "5TH", "OCT"], 2),
    // how loud the added note is, relative to the key
    ParamDesc::continuous(
        "velocity",
        "VEL",
        0.0,
        1.0,
        Curve::Linear,
        Unit::Percent,
        0.7,
    ),
];

// One page of at most 4 params, each on it (the OP-1 rule; validate refuses more). Strips 1..4 left to right.
static PAGES: [PageDesc; 1] = [PageDesc {
    title: "HARMONY",
    params: &[0, 1],
}];

static TELEMETRY: [&str; 2] = ["notes", "held"];

pub static DESC: ModuleDesc = ModuleDesc {
    about: "TODO: one line for the picker, in plain words",
    // The id is what you type in `just module <id>` and `--shape <id>` / `--play <id>`.
    id: "tplseq",
    name: "TPLSEQ",
    kind: Kind::Sequencer,
    params: &PARAMS,
    pages: &PAGES,
    // The trackpad click (Space for now): `Some(ActionDesc { name: "LATCH" })`. The module
    // gets `actions: &[ActionEvent]` with Press and Release; ignore a Release with no Press.
    action: None,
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
