use oqo_module::{Curve, EffectSlot, Kind, ModuleDesc, PageDesc, ParamDesc, PresetDesc, Unit};

/// The musical divisions TIME locks to (length in beats = quarter notes, name).
pub const DIVISIONS: [(f32, &str); 15] = [
    (0.125, "1/32"),
    (1.0 / 6.0, "1/16T"),
    (0.1875, "1/32."),
    (0.25, "1/16"),
    (1.0 / 3.0, "1/8T"),
    (0.375, "1/16."),
    (0.5, "1/8"),
    (2.0 / 3.0, "1/4T"),
    (0.75, "1/8."),
    (1.0, "1/4"),
    (4.0 / 3.0, "1/2T"),
    (1.5, "1/4."),
    (2.0, "1/2"),
    (3.0, "1/2."),
    (4.0, "1BAR"),
];

/// How close (in log distance: 0.035 is 3.5 %) TIME has to be to a division to lock to it.
const DETENT: f32 = 0.035;

/// TIME in beats through the detents: within a few percent of a division it *is* that
/// division (tempo-synced), anywhere between it is free (still measured in beats, so it
/// follows the tempo). One param, no mode: the mapping never depends on another param.
/// Returns the beats and the index into [`DIVISIONS`] when locked.
pub fn snap(beats: f32) -> (f32, Option<usize>) {
    let b = beats.max(1e-3);
    let mut best: Option<(usize, f32)> = None;
    for (i, (d, _)) in DIVISIONS.iter().enumerate() {
        let dist = (b / d).ln().abs();
        if dist < DETENT && best.is_none_or(|(_, bd)| dist < bd) {
            best = Some((i, dist));
        }
    }
    match best {
        Some((i, _)) => (DIVISIONS[i].0, Some(i)),
        None => (b, None),
    }
}

// TIME: 1/32 note to one bar, exponential travel, magnetic at the divisions (see `snap`).
// FEEDBK is how much of each echo comes round again; TONE darkens (-) or thins (+) the
// echoes as they go round; MIX is the echoes' level against the dry signal (which stays).
static PARAMS: [ParamDesc; 4] = [
    ParamDesc::continuous("time", "TIME", 0.125, 4.0, Curve::Exp, Unit::Beats, 0.75),
    ParamDesc::continuous(
        "feedbk",
        "FEEDBK",
        0.0,
        0.95,
        Curve::Linear,
        Unit::Percent,
        0.45,
    ),
    ParamDesc::bipolar("tone", "TONE", 1.0, Curve::Linear, Unit::None),
    ParamDesc::continuous("mix", "MIX", 0.0, 1.0, Curve::Linear, Unit::Percent, 0.35),
];

static PAGES: [PageDesc; 1] = [PageDesc {
    title: "ECHO",
    params: &[0, 1, 2, 3],
}];

static PRESETS: [PresetDesc; 2] = [
    PresetDesc {
        name: "dotted",
        values: &[("time", 0.75), ("feedbk", 0.5), ("mix", 0.4)],
    },
    PresetDesc {
        name: "slap",
        values: &[("time", 0.125), ("feedbk", 0.2), ("mix", 0.3)],
    },
];

static TELEMETRY: [&str; 4] = ["in", "wet", "seconds", "ringing"];

pub static DESC: ModuleDesc = ModuleDesc {
    id: "delay",
    name: "DELAY",
    kind: Kind::Effect {
        slot: EffectSlot::Space,
    },
    params: &PARAMS,
    pages: &PAGES,
    action: None,
    presets: &PRESETS,
    telemetry: &TELEMETRY,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn declaration_is_valid() {
        DESC.validate().unwrap();
    }

    #[test]
    fn time_locks_to_divisions_and_is_free_between() {
        assert_eq!(
            snap(0.76),
            (0.75, Some(8)),
            "a hair off the dotted eighth locks"
        );
        assert_eq!(snap(1.0).1, Some(9));
        let (b, i) = snap(0.62);
        assert!(i.is_none() && b == 0.62, "between 1/8 and 1/4T it is free");
        // every division is reachable on the strip: the detent of one never swallows the next
        for (d, _) in DIVISIONS {
            assert_eq!(snap(d).0, d);
        }
    }
}
