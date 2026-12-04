//! Host-owned params of a voiced instrument (`Slot::Host`): the ENV page
//! (A D S R). Same `ParamDesc` machinery as a module's own params, so they are
//! recordable and presettable by the same code. Page ENV is A D S R; page
//! SETTINGS (shift layer) is MODE / GLIDE / VOICES / BEND.

use oqo_module::{Curve, Kind, ModuleDesc, PageDesc, ParamDesc, Scale, Unit};

pub const ENV_ATTACK: usize = 0;
pub const ENV_DECAY: usize = 1;
pub const ENV_SUSTAIN: usize = 2;
pub const ENV_RELEASE: usize = 3;
pub const MODE: usize = 4;
pub const GLIDE: usize = 5;
pub const VOICES: usize = 6;
pub const BEND: usize = 7;
/// SONG page (global, not the instrument's): the clock and the scale. The
/// engine reads them as tempo and `Scale`; they are ordinary host params, so
/// the strips, record/replay and later motion lanes treat them like any other.
pub const TEMPO: usize = 8;
pub const KEY: usize = 9;
pub const SCALE: usize = 10;

/// `MODE` choices (the plain value is the index).
pub const MODE_POLY: usize = 0;
pub const MODE_MONO: usize = 1;
pub const MODE_LEGATO: usize = 2;
/// `BEND` choices in semitones (index → range). Nothing sends `Bend` yet (contract
/// open question 6); the range clamps it when something does.
pub const BEND_RANGES: [f32; 7] = [0.0, 1.0, 2.0, 5.0, 7.0, 12.0, 24.0];

/// Times are "seconds to fall 60 dB" for decay and release; attack is a linear ramp.
pub static HOST_PARAMS: [ParamDesc; 11] = [
    ParamDesc::continuous(
        "env.a",
        "ATTACK",
        0.001,
        1.0,
        Curve::Exp,
        Unit::Seconds,
        0.002,
    ),
    ParamDesc::continuous("env.d", "DECAY", 0.02, 5.0, Curve::Exp, Unit::Seconds, 0.8),
    ParamDesc::continuous(
        "env.s",
        "SUSTAIN",
        0.0,
        1.0,
        Curve::Linear,
        Unit::None,
        0.12,
    ),
    ParamDesc::continuous(
        "env.r",
        "RELEASE",
        0.02,
        5.0,
        Curve::Exp,
        Unit::Seconds,
        0.25,
    ),
    ParamDesc::stepped("mode", "MODE", &["POLY", "MONO", "LEGATO"], MODE_POLY),
    // constant-time portamento: the pitch reaches the new note exactly after GLIDE
    ParamDesc::continuous(
        "glide",
        "GLIDE",
        0.0,
        2.0,
        Curve::Pow(2.0),
        Unit::Seconds,
        0.0,
    ),
    // the default is replaced by the module's `default_voices` (see `defaults_norm`)
    ParamDesc::stepped(
        "voices",
        "VOICES",
        &["1", "2", "3", "4", "5", "6", "7", "8"],
        7,
    ),
    ParamDesc::stepped("bend", "BEND", &["0", "1", "2", "5", "7", "12", "24"], 2),
    // whole BPM (the engine rounds); 120 to start
    ParamDesc::continuous(
        "tempo",
        "TEMPO",
        40.0,
        240.0,
        Curve::Linear,
        Unit::Bpm,
        DEFAULT_TEMPO,
    ),
    ParamDesc::stepped(
        "key",
        "KEY",
        &[
            "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
        ],
        0,
    ),
    // 8 choices: still absolute zones on the strip
    ParamDesc::stepped(
        "scale",
        "SCALE",
        &[
            "MAJOR",
            "MINOR",
            "DORIAN",
            "LYDIAN",
            "MIXOLYD",
            "MAJ PENT",
            "MIN PENT",
            "CHROMATIC",
        ],
        1,
    ),
];

pub const DEFAULT_TEMPO: f32 = 120.0;
/// MIDI note of key C (C3): degree 0 of every scale is this plus the KEY index.
pub const KEY_BASE: u8 = 48;

const fn mask(semis: &[u8]) -> u16 {
    let mut m = 0;
    let mut i = 0;
    while i < semis.len() {
        m |= 1 << semis[i];
        i += 1;
    }
    m
}

/// Pitch-class sets of the `SCALE` choices, in label order.
pub const SCALES: [u16; 8] = [
    mask(&[0, 2, 4, 5, 7, 9, 11]),
    mask(&[0, 2, 3, 5, 7, 8, 10]),
    mask(&[0, 2, 3, 5, 7, 9, 10]),
    mask(&[0, 2, 4, 6, 7, 9, 11]),
    mask(&[0, 2, 4, 5, 7, 9, 10]),
    mask(&[0, 2, 4, 7, 9]),
    mask(&[0, 3, 5, 7, 10]),
    0xfff,
];

/// The global scale for a KEY and SCALE choice index.
pub fn song_scale(key: usize, scale: usize) -> Scale {
    Scale {
        base: KEY_BASE + key.min(11) as u8,
        mask: SCALES[scale.min(SCALES.len() - 1)],
    }
}

/// The SONG page (shift layer, reached with shift+→ from ENV): TEMPO, KEY, SCALE.
pub static SONG_PAGE: PageDesc = PageDesc {
    title: "SONG",
    params: &[TEMPO as u8, KEY as u8, SCALE as u8],
};

pub static HOST_PAGES: [PageDesc; 2] = [
    PageDesc {
        title: "ENV",
        params: &[
            ENV_ATTACK as u8,
            ENV_DECAY as u8,
            ENV_SUSTAIN as u8,
            ENV_RELEASE as u8,
        ],
    },
    PageDesc {
        title: "SETTINGS",
        params: &[MODE as u8, GLIDE as u8, VOICES as u8, BEND as u8],
    },
];

/// SETTINGS of a one-voice module: no VOICES strip.
pub static SETTINGS_ONE_VOICE: PageDesc = PageDesc {
    title: "SETTINGS",
    params: &[MODE as u8, GLIDE as u8, BEND as u8],
};

/// The module's host pages in order: ENV (only with the host envelope), then
/// SETTINGS (without VOICES for a one-voice module). `None` for kinds that have
/// no host voice handling.
pub fn host_pages(desc: &ModuleDesc) -> Vec<&'static PageDesc> {
    let Kind::Voiced { spec, .. } = desc.kind else {
        return Vec::new();
    };
    let mut v = Vec::new();
    if spec.env == oqo_module::EnvPolicy::Host {
        v.push(&HOST_PAGES[0]);
    }
    v.push(if spec.max_voices > 1 {
        &HOST_PAGES[1]
    } else {
        &SETTINGS_ONE_VOICE
    });
    v
}

/// Normalised start values of the host params for this module (VOICES starts at
/// the module's `default_voices`).
pub fn defaults_norm(desc: &ModuleDesc) -> Vec<f32> {
    let mut v: Vec<f32> = HOST_PARAMS.iter().map(ParamDesc::default_norm).collect();
    if let Kind::Voiced { spec, .. } = desc.kind {
        v[VOICES] = HOST_PARAMS[VOICES].to_norm(spec.default_voices.clamp(1, 8) as f32 - 1.0);
    }
    v
}
