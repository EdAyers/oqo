use oqo_module::{Curve, EffectSlot, Kind, ModuleDesc, PageDesc, ParamDesc, PresetDesc, Unit};

pub const SHAPES: [&str; 3] = ["SOFT", "HARD", "FOLD"];

// DRIVE is in dB (0 dB = the signal as it is); SHAPE picks the curve; TONE tilts the
// result dark (-) to bright (+); MIX is dry/wet (at 0 the effect is the dry signal, exactly).
static PARAMS: [ParamDesc; 4] = [
    ParamDesc::continuous("drive", "DRIVE", 0.0, 36.0, Curve::Linear, Unit::Db, 12.0),
    ParamDesc::stepped("shape", "SHAPE", &SHAPES, 0),
    ParamDesc::bipolar("tone", "TONE", 1.0, Curve::Linear, Unit::None),
    ParamDesc::continuous("mix", "MIX", 0.0, 1.0, Curve::Linear, Unit::Percent, 1.0),
];

static PAGES: [PageDesc; 1] = [PageDesc {
    title: "DRIVE",
    params: &[0, 1, 2, 3],
}];

static PRESETS: [PresetDesc; 2] = [
    PresetDesc {
        name: "warm",
        values: &[("drive", 8.0), ("tone", -0.3), ("mix", 0.6)],
    },
    PresetDesc {
        name: "fuzz",
        values: &[("drive", 30.0), ("shape", 1.0), ("mix", 0.8)],
    },
];

static TELEMETRY: [&str; 2] = ["in", "out"];

pub static DESC: ModuleDesc = ModuleDesc {
    about: "Saturation and fold: warm to broken",
    id: "drive",
    name: "DRIVE",
    kind: Kind::Effect {
        slot: EffectSlot::Colour,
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
