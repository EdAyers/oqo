use oqo_module::{
    Curve, EnvPolicy, KeyLayout, Kind, ModuleDesc, PageDesc, ParamDesc, Unit, VoiceSpec,
};

pub const VOICES: u8 = 8;

/// The post-filter saturation, no longer a strip (one page of four): 1.54 is the old default.
pub const DRIVE: f32 = 1.54;

static PARAMS: [ParamDesc; 4] = [
    ParamDesc::continuous(
        "cutoff",
        "CUTOFF",
        90.0,
        13000.0,
        Curve::Exp,
        Unit::Hz,
        1400.0,
    ),
    // Q; damping k = 0.55 / Q
    ParamDesc::continuous("res", "RES", 0.35, 9.0, Curve::Exp, Unit::None, 0.8),
    // how far the host envelope (ENV page) opens the filter, in octaves. The envelope
    // itself is the host's; this amount is the saw's, so it lives on the SOUND page.
    ParamDesc::continuous("env", "SWEEP", 0.0, 4.0, Curve::Linear, Unit::None, 2.2),
    ParamDesc::continuous(
        "detune",
        "DETUNE",
        0.0,
        45.0,
        Curve::Linear,
        Unit::Cents,
        9.0,
    ),
];

static PAGES: [PageDesc; 1] = [PageDesc {
    title: "SOUND",
    params: &[0, 1, 2, 3],
}];

/// Words 0..3 are module-wide; words 8.. are per voice (indexed by `ctx.index`).
pub const TEL_CUTOFF: usize = 0;
pub const TEL_Q: usize = 1;
pub const TEL_DRIVE: usize = 2;
pub const TEL_VOICE0: usize = 8;

static TELEMETRY: [&str; 16] = [
    "cutoff", "q", "drive", "", "", "", "", "", "v0", "v1", "v2", "v3", "v4", "v5", "v6", "v7",
];

pub static DESC: ModuleDesc = ModuleDesc {
    about: "Two detuned saws through a filter you can sweep",
    id: "saw",
    name: "SAW",
    kind: Kind::Voiced {
        spec: VoiceSpec {
            max_voices: VOICES,
            default_voices: VOICES,
            env: EnvPolicy::Host,
        },
        keys: KeyLayout::Isomorphic,
    },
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
