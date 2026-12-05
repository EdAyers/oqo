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

/// Labels of the `TARGET` params: choice 0 is OFF, choice `k` is entry `k - 1` of the
/// track's target table (`targets.rs`). The strip shows the real name, not these.
pub static TARGET_LABELS: [&str; 64] = [
    "OFF", "T1", "T2", "T3", "T4", "T5", "T6", "T7", "T8", "T9", "T10", "T11", "T12", "T13", "T14",
    "T15", "T16", "T17", "T18", "T19", "T20", "T21", "T22", "T23", "T24", "T25", "T26", "T27",
    "T28", "T29", "T30", "T31", "T32", "T33", "T34", "T35", "T36", "T37", "T38", "T39", "T40",
    "T41", "T42", "T43", "T44", "T45", "T46", "T47", "T48", "T49", "T50", "T51", "T52", "T53",
    "T54", "T55", "T56", "T57", "T58", "T59", "T60", "T61", "T62", "T63",
];

/// Modulator slots per track.
pub const MODS: usize = 3;
/// Most targets a modulator can pick (choice 0 is OFF).
pub const MAX_TARGETS: usize = 63;
/// `TARGET` of modulator slot `i` (host param index); `DEPTH` follows it.
pub const fn mod_target(i: usize) -> usize {
    SCALE + 1 + 2 * i
}
pub const fn mod_depth(i: usize) -> usize {
    SCALE + 2 + 2 * i
}
/// Host params in all: ENV, SETTINGS, SONG, then TARGET/DEPTH per modulator slot.
pub const N_HOST: usize = SCALE + 1 + 2 * MODS;

/// Times are "seconds to fall 60 dB" for decay and release; attack is a linear ramp.
pub static HOST_PARAMS: [ParamDesc; N_HOST] = [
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
    // ROUTING of modulator slot 1..3: where it goes and how far (normalised units: depth
    // 1.0 sweeps the whole strip). Host params like any other, so they are recordable
    // and randomisable; the depth is not itself modulatable.
    ParamDesc::stepped("mod1.target", "TARGET", &TARGET_LABELS, 0),
    ParamDesc::bipolar("mod1.depth", "DEPTH", 1.0, Curve::Linear, Unit::None)
        .with_modulatable(false),
    ParamDesc::stepped("mod2.target", "TARGET", &TARGET_LABELS, 0),
    ParamDesc::bipolar("mod2.depth", "DEPTH", 1.0, Curve::Linear, Unit::None)
        .with_modulatable(false),
    ParamDesc::stepped("mod3.target", "TARGET", &TARGET_LABELS, 0),
    ParamDesc::bipolar("mod3.depth", "DEPTH", 1.0, Curve::Linear, Unit::None)
        .with_modulatable(false),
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

/// The ROUTING page of modulator slot `i` (the shift layer of that modulator's pages).
pub static ROUTING_PAGES: [PageDesc; MODS] = [
    PageDesc {
        title: "ROUTING",
        params: &[mod_target(0) as u8, mod_depth(0) as u8],
    },
    PageDesc {
        title: "ROUTING",
        params: &[mod_target(1) as u8, mod_depth(1) as u8],
    },
    PageDesc {
        title: "ROUTING",
        params: &[mod_target(2) as u8, mod_depth(2) as u8],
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
