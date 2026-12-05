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
static PARAMS: [ParamDesc; 2] = [
    // 0..1, resolution at the low end
    ParamDesc::continuous(
        "timbre",
        "TIMBRE",
        0.0,
        1.0,
        Curve::Pow(2.0),
        Unit::None,
        0.3,
    ),
    // ± 50 cents around the note, centre detent on the strip
    ParamDesc::bipolar("fine", "FINE", 50.0, Curve::Linear, Unit::Cents),
];

// One page of at most 4 params, each on it (the OP-1 rule; validate refuses more). Strips 1..4 left to right.
static PAGES: [PageDesc; 1] = [PageDesc {
    title: "SOUND",
    params: &[0, 1],
}];

static TELEMETRY: [&str; 16] = [
    "", "", "", "", "", "", "", "", "v0", "v1", "v2", "v3", "v4", "v5", "v6", "v7",
];

pub static DESC: ModuleDesc = ModuleDesc {
    about: "TODO: one line for the picker, in plain words",
    // The id is what you type in `just module <id>` and `just run --module <id>`.
    id: "template",
    name: "TEMPLATE",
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
