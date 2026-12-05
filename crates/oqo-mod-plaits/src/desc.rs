use oqo_module::{
    Curve, EnvPolicy, KeyLayout, Kind, ModuleDesc, PageDesc, ParamDesc, Unit, VoiceSpec,
};

/// Voices created up front (`max_voices`).
pub const VOICES: u8 = 8;
/// Voices the host plays by default (about 0.3% of a core each, see plans/dsp.md).
pub const DEFAULT_VOICES: u8 = 6;

/// Telemetry: word 0 is the Plaits engine index a voice runs (latest wins), words 8.. are one
/// output level per voice (indexed by `ctx.index`).
pub const TEL_ENGINE: usize = 0;
pub const TEL_VOICE0: usize = 8;

/// MODEL strip position -> (strip label, Plaits firmware engine number). The firmware order
/// is by history (new engines 0-7, old 8-23); the strip is ordered by family so that
/// travelling along it is a walk through related sounds: oscillators, FM, textures, then
/// things that strike, then drums.
pub const MODELS: [(&str, usize); 24] = [
    ("VA", 8),
    ("VCF", 0),
    ("PD", 1),
    ("WSHAPE", 9),
    ("FM", 10),
    ("DX BNK1", 2),
    ("DX BNK2", 3),
    ("DX BNK3", 4),
    ("GRAIN", 11),
    ("ADD", 12),
    ("WAVES", 13),
    ("TERRAIN", 5),
    ("STRMACH", 6),
    ("CHIP", 7),
    ("CHORD", 14),
    ("SPEECH", 15),
    ("SWARM", 16),
    ("NOISE", 17),
    ("PARTCL", 18),
    ("STRING", 19),
    ("MODAL", 20),
    ("KICK", 21),
    ("SNARE", 22),
    ("HAT", 23),
];

/// Loudness trim per strip position, so that every model's chord sits at about the same level
/// (measured from `tests/engines.rs`: Plaits' engines are normalised for a modular, not to
/// each other; the physical models and hat are 10-20 dB quieter than the oscillators).
pub const MODEL_GAIN: [f32; 24] = [
    1.0, 1.2, 0.8, 1.2, 1.0, 1.0, 0.8, 1.8, 1.1, 1.2, 1.3, 0.8, 1.8, 1.6, 0.9, 2.5, 1.8, 1.1, 4.0,
    4.0, 2.5, 1.5, 1.8, 3.0,
];

/// Strip labels, derived by hand from `MODELS` (a const fn cannot build a slice of
/// `&str` from a tuple table; the unit test keeps the two in step).
static MODEL_LABELS: [&str; 24] = [
    "VA", "VCF", "PD", "WSHAPE", "FM", "DX BNK1", "DX BNK2", "DX BNK3", "GRAIN", "ADD", "WAVES",
    "TERRAIN", "STRMACH", "CHIP", "CHORD", "SPEECH", "SWARM", "NOISE", "PARTCL", "STRING", "MODAL",
    "KICK", "SNARE", "HAT",
];

// MODEL picks the instrument, the other three are Plaits' own HARMONICS / TIMBRE / MORPH:
// their meaning is the engine's (that is the whole design of Plaits: three macro knobs
// whose job changes per model, e.g. VA: detune/shape/pulse-width; KICK: tone/punch/decay).
// Plaits' pitch FINE, decay and LPG colour are not worth a strip: pitch is the keys, decay
// is the host ENV page, and the LPG is not used (ENV is the host's).
static PARAMS: [ParamDesc; 4] = [
    ParamDesc::stepped("model", "MODEL", &MODEL_LABELS, 0),
    ParamDesc::continuous("harm", "HARM", 0.0, 1.0, Curve::Linear, Unit::None, 0.5),
    ParamDesc::continuous("timbre", "TIMBRE", 0.0, 1.0, Curve::Linear, Unit::None, 0.5),
    ParamDesc::continuous("morph", "MORPH", 0.0, 1.0, Curve::Linear, Unit::None, 0.5),
];

static PAGES: [PageDesc; 1] = [PageDesc {
    title: "PLAITS",
    params: &[0, 1, 2, 3],
}];

static TELEMETRY: [&str; 16] = [
    "engine", "", "", "", "", "", "", "", "v0", "v1", "v2", "v3", "v4", "v5", "v6", "v7",
];

pub static DESC: ModuleDesc = ModuleDesc {
    about: "24 synth engines in one: analog, FM, speech, strings, drums",
    id: "plaits",
    name: "PLAITS",
    kind: Kind::Voiced {
        spec: VoiceSpec {
            max_voices: VOICES,
            default_voices: DEFAULT_VOICES,
            // Host ENV: it plays with every voice mode (mono, legato, glide) and gives
            // sustaining pads from engines that Plaits itself would only ping.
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

    #[test]
    fn labels_match_models_and_cover_every_engine_once() {
        let mut seen = [false; 24];
        for (i, (label, engine)) in super::MODELS.iter().enumerate() {
            assert_eq!(super::MODEL_LABELS[i], *label);
            assert!(!seen[*engine]);
            seen[*engine] = true;
        }
        assert!(seen.iter().all(|s| *s));
    }
}
