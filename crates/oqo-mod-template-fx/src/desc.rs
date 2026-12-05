use oqo_module::{Curve, EffectSlot, Kind, ModuleDesc, PageDesc, ParamDesc, Unit};

// Params: <= 7-char names (a strip label), ids are forever (presets key on them), defaults
// are in PLAIN units. Order here = the indices in `lib.rs::p`. Name the dry/wet param
// `mix` with 0 = dry: the harness then checks that MIX 0 is the input, exactly.
static PARAMS: [ParamDesc; 2] = [
    ParamDesc::continuous(
        "cutoff",
        "CUTOFF",
        200.0,
        18000.0,
        Curve::Exp,
        Unit::Hz,
        3000.0,
    ),
    ParamDesc::continuous("mix", "MIX", 0.0, 1.0, Curve::Linear, Unit::Percent, 1.0),
];

// One engine page of at most 4 params, strips 1..4 left to right.
static PAGES: [PageDesc; 1] = [PageDesc {
    title: "FILTER",
    params: &[0, 1],
}];

static TELEMETRY: [&str; 1] = ["out"];

pub static DESC: ModuleDesc = ModuleDesc {
    about: "TODO: one line for the picker, in plain words",
    // The id is what you type in `just module <id>` and `--colour <id>`.
    id: "tplfx",
    name: "TPLFX",
    // Colour (before the space slot: drive, filter, chorus), Space (delay, reverb: it has
    // a tail) or Glue (the master bus: compressor, limiter). The picker only offers an
    // effect for the slot it declares.
    kind: Kind::Effect {
        slot: EffectSlot::Colour,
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
