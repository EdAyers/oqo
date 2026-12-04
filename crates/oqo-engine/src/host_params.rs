//! Host-owned params of a voiced instrument (`Slot::Host`): the ENV page
//! (A D S R). Same `ParamDesc` machinery as a module's own params, so they are
//! recordable and presettable by the same code. SETTINGS (mode, voices, glide,
//! bend) arrives with M3.

use oqo_module::{Curve, PageDesc, ParamDesc, Unit};

pub const ENV_ATTACK: usize = 0;
pub const ENV_DECAY: usize = 1;
pub const ENV_SUSTAIN: usize = 2;
pub const ENV_RELEASE: usize = 3;

/// Times are "seconds to fall 60 dB" for decay and release; attack is a linear ramp.
pub static HOST_PARAMS: [ParamDesc; 4] = [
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
];

pub static HOST_PAGES: [PageDesc; 1] = [PageDesc {
    title: "ENV",
    params: &[0, 1, 2, 3],
}];
