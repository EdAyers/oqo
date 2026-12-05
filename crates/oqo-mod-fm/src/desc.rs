use oqo_module::{
    Curve, EnvPolicy, KeyLayout, Kind, ModuleDesc, PageDesc, ParamDesc, Unit, VoiceSpec,
};

/// Voices created up front (`max_voices`); the host plays up to `default_voices`.
pub const VOICES: u8 = 8;

/// Telemetry words: the DSP half writes them every block, the view reads them.
/// Words 8.. are one per voice (indexed by `ctx.index`).
pub const TEL_VOICE0: usize = 8;

// Params: ≤ 7-char names (a strip label), ids are forever (presets key on them),
// defaults are in PLAIN units. Order here = the indices in `lib.rs::p`.
pub const RATIOS: [f32; 8] = [0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 5.0, 7.0];

static PARAMS: [ParamDesc; 4] = [
    ParamDesc::stepped(
        "ratio",
        "RATIO",
        &["0.5", "1", "1.5", "2", "3", "4", "5", "7"],
        1,
    ),
    ParamDesc::continuous("index", "INDEX", 0.0, 8.0, Curve::Pow(2.0), Unit::None, 1.5),
    ParamDesc::continuous(
        "fback",
        "FBACK",
        0.0,
        1.0,
        Curve::Pow(2.0),
        Unit::None,
        0.15,
    ),
    // how much the host envelope sweeps the index (0 = static, 1 = full pluck)
    ParamDesc::continuous("snap", "SNAP", 0.0, 1.0, Curve::Linear, Unit::None, 0.6),
];

static PAGES: [PageDesc; 1] = [PageDesc {
    title: "FM",
    params: &[0, 1, 2, 3],
}];

static TELEMETRY: [&str; 16] = [
    "", "", "", "", "", "", "", "", "v0", "v1", "v2", "v3", "v4", "v5", "v6", "v7",
];

pub static DESC: ModuleDesc = ModuleDesc {
    about: "Two-operator FM: glassy bells to metallic bite",
    // The id is what you type in `just module <id>` and `just run --module <id>`.
    id: "fm",
    name: "FM",
    kind: Kind::Voiced {
        spec: VoiceSpec {
            max_voices: VOICES,
            default_voices: VOICES,
            // Host: the host runs a per-voice ADSR (ENV page) and frees the voice.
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
