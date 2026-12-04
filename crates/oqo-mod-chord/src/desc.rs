use oqo_module::{Kind, ModuleDesc, PageDesc, ParamDesc, Unit};

pub const SIZES: [&str; 4] = ["DYAD", "TRIAD", "7TH", "9TH"];
pub const SUS: [&str; 3] = ["OFF", "SUS2", "SUS4"];
pub const INV: [&str; 4] = ["ROOT", "1ST", "2ND", "3RD"];
pub const VOICING: [&str; 3] = ["CLOSE", "OPEN", "WIDE"];
/// Longest strum: the time from the first note of a chord to the last, in seconds.
pub const MAX_STRUM: f32 = 0.12;

static PARAMS: [ParamDesc; 5] = [
    ParamDesc::stepped("size", "SIZE", &SIZES, 1),
    ParamDesc::stepped("sus", "SUS", &SUS, 0),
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

static PAGES: [PageDesc; 2] = [
    PageDesc {
        title: "CHORD",
        params: &[0, 1, 2, 3],
    },
    PageDesc {
        title: "PLAY",
        params: &[4],
    },
];

static TELEMETRY: [&str; 14] = [
    "root", "count", "chords", "held", "", "", "", "", "d0", "d1", "d2", "d3", "d4", "d5",
];

pub static DESC: ModuleDesc = ModuleDesc {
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
