use oqo_module::{Curve, EffectSlot, Kind, ModuleDesc, PageDesc, ParamDesc, PresetDesc, Unit};

// THRESH: where the bus starts being held down; RATIO: how hard (1 = not at all);
// RELEASE: how fast it lets go; MAKEUP: gain after the compressor.
static PARAMS: [ParamDesc; 4] = [
    ParamDesc::continuous(
        "thresh",
        "THRESH",
        -30.0,
        0.0,
        Curve::Linear,
        Unit::Db,
        -8.0,
    ),
    ParamDesc::continuous("ratio", "RATIO", 1.0, 10.0, Curve::Exp, Unit::Ratio, 2.0),
    ParamDesc::continuous(
        "release",
        "RELEASE",
        0.05,
        1.0,
        Curve::Exp,
        Unit::Seconds,
        0.25,
    ),
    ParamDesc::continuous("makeup", "MAKEUP", 0.0, 12.0, Curve::Linear, Unit::Db, 0.0),
];

static PAGES: [PageDesc; 1] = [PageDesc {
    title: "GLUE",
    params: &[0, 1, 2, 3],
}];

static PRESETS: [PresetDesc; 2] = [
    PresetDesc {
        name: "gentle",
        values: &[("thresh", -8.0), ("ratio", 2.0), ("makeup", 1.0)],
    },
    PresetDesc {
        name: "squash",
        values: &[
            ("thresh", -24.0),
            ("ratio", 8.0),
            ("release", 0.12),
            ("makeup", 6.0),
        ],
    },
];

static TELEMETRY: [&str; 3] = ["reduction", "level", "out"];

pub static DESC: ModuleDesc = ModuleDesc {
    about: "Bus compressor: holds the whole mix together",
    id: "glue",
    name: "GLUE",
    kind: Kind::Effect {
        slot: EffectSlot::Glue,
    },
    params: &PARAMS,
    pages: &PAGES,
    action: None,
    presets: &PRESETS,
    telemetry: &TELEMETRY,
};

#[cfg(test)]
mod tests {
    #[test]
    fn declaration_is_valid() {
        super::DESC.validate().unwrap();
    }
}
