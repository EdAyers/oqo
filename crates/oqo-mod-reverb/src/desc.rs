use oqo_module::{Curve, EffectSlot, Kind, ModuleDesc, PageDesc, ParamDesc, Unit};

// Four strips for a plate-style reverb (Dattorro's figure-eight tank):
//
// * SIZE   scales every delay in the tank: a small bright room at 0, a hall at 1. Moving it
//          while a tail rings bends the tail like tape (the delays are interpolated and
//          the size is slewed over ~100 ms, so it never clicks).
// * DECAY  the time for the tail to fall 60 dB (RT60), 0.3 s to 20 s, the same for any SIZE
//          (the loop gain is computed from the loop length) down to a floor that SIZE sets
//          (a big room cannot have a short tail: ~0.9 s at SIZE 1, ~0.5 s at 0).
//          The top of the strip is a twist: above ~12 s the room freezes: the input fades
//          out and the loop stops losing energy, so what is ringing when you get there is
//          held as a pad (turn it back down to let it go).
// * TONE   how dark the tail gets as it ages (a lowpass inside the loop, 0.8 kHz to
//          14 kHz): low = a dark cave whose treble dies first, high = bright and glassy.
// * MIX    dry/wet; 0 is the input back exactly.
//
// Fixed, because they are not worth a strip: the four input diffusers, 0.7/0.5 allpass
// coefficients, the 1 Hz / 0.7 Hz modulation of two tank allpasses (it hides the metallic
// ringing of a static plate), no pre-delay.
static PARAMS: [ParamDesc; 4] = [
    ParamDesc::continuous("size", "SIZE", 0.0, 1.0, Curve::Linear, Unit::None, 0.5),
    ParamDesc::continuous("decay", "DECAY", 0.3, 20.0, Curve::Exp, Unit::Seconds, 2.5),
    ParamDesc::continuous("tone", "TONE", 0.0, 1.0, Curve::Linear, Unit::None, 0.6),
    ParamDesc::continuous("mix", "MIX", 0.0, 1.0, Curve::Linear, Unit::Percent, 0.3),
];

static PAGES: [PageDesc; 1] = [PageDesc {
    title: "REVERB",
    params: &[0, 1, 2, 3],
}];

static TELEMETRY: [&str; 3] = ["wet", "tail", "freeze"];

pub static DESC: ModuleDesc = ModuleDesc {
    about: "Plate reverb from small room to frozen hall",
    id: "reverb",
    name: "REVERB",
    kind: Kind::Effect {
        slot: EffectSlot::Space,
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
