use oqo_module::{Kind, ModuleDesc, PageDesc, ParamDesc, Unit};

/// TYPE: how many notes and which third. SUS2/SUS4 are triads with the third replaced
/// (opt still turns any chord to sus4 while held, ctrl adds a 7th).
pub const TYPES: [&str; 6] = ["DYAD", "TRIAD", "SUS2", "SUS4", "7TH", "9TH"];
/// (`size`, `sus`) of each TYPE, as `seq::stack` takes them.
pub const TYPE_SHAPE: [(usize, usize); 6] = [(0, 0), (1, 0), (1, 1), (1, 2), (2, 0), (3, 0)];
pub const INV: [&str; 4] = ["ROOT", "1ST", "2ND", "3RD"];
pub const VOICING: [&str; 3] = ["CLOSE", "OPEN", "WIDE"];
/// Longest strum: the time from the first note of a chord to the last, in seconds.
pub const MAX_STRUM: f32 = 0.12;

static PARAMS: [ParamDesc; 4] = [
    ParamDesc::stepped("type", "TYPE", &TYPES, 1),
    ParamDesc::stepped("inv", "INV", &INV, 0),
    ParamDesc::stepped("voicing", "VOICING", &VOICING, 0),
    ParamDesc::continuous(
        "strum",
        "STRUM",
        0.0,
        MAX_STRUM,
        oqo_module::Curve::Pow(2.0),
        Unit::Seconds,
        0.0,
    ),
];

static PAGES: [PageDesc; 1] = [PageDesc {
    title: "CHORD",
    params: &[0, 1, 2, 3],
}];

static TELEMETRY: [&str; 14] = [
    "root", "count", "chords", "held", "", "", "", "", "d0", "d1", "d2", "d3", "d4", "d5",
];

pub static DESC: ModuleDesc = ModuleDesc {
    about: "One key plays a whole chord, right in any scale",
    id: "chord",
    name: "CHORD",
    kind: Kind::Sequencer,
    params: &PARAMS,
    pages: &PAGES,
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
