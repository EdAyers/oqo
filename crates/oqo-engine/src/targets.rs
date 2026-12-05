//! What a modulator can aim at: the track's *target table*. The engine (to apply
//! modulation), the session (to turn a touched strip into a target) and the screen
//! (the picker) all build the same table from the same descriptors, so a `TARGET`
//! host param (choice 0 = OFF, choice `k` = entry `k - 1`) means the same everywhere.
//!
//! Order is signal order: the shape and play sequencers, the instrument, the host's
//! envelope (and glide), then the params of the lower-numbered modulators. Modulator
//! `j` may modulate modulator `i` only if `i < j`, and the engine evaluates the
//! highest slot first: a modulator's value never depends on a later one, so there
//! are no cycles by construction.

use crate::host_params::{
    ENV_ATTACK, ENV_DECAY, ENV_RELEASE, ENV_SUSTAIN, GLIDE, HOST_PARAMS, MAX_TARGETS, MODS,
};
use oqo_module::{EnvPolicy, Kind, ModuleDesc, ParamAddr, ParamDesc, Slot};

/// One entry of the table.
#[derive(Clone, Debug, PartialEq)]
pub struct Target {
    pub slot: Slot,
    pub param: u16,
    /// Column label in the picker: the module's name (`ENV` for the host's).
    pub module: String,
    /// The strip label.
    pub name: &'static str,
}

impl Target {
    pub fn addr(&self) -> ParamAddr {
        ParamAddr {
            track: 0,
            slot: self.slot,
            param: self.param,
        }
    }
}

/// The modules of a track, as descriptors (`None` = empty slot).
#[derive(Clone, Copy)]
pub struct Modules<'a> {
    pub inst: &'a ModuleDesc,
    pub seqs: [Option<&'a ModuleDesc>; 2],
    pub mods: [Option<&'a ModuleDesc>; MODS],
}

fn push_params(out: &mut Vec<Target>, slot: Slot, module: String, params: &'static [ParamDesc]) {
    for (i, p) in params.iter().enumerate() {
        if p.modulatable {
            out.push(Target {
                slot,
                param: i as u16,
                module: module.clone(),
                name: p.name,
            });
        }
    }
}

/// The table for modulator slot `for_slot` (at most [`MAX_TARGETS`] entries).
pub fn targets(m: &Modules, for_slot: usize) -> Vec<Target> {
    let mut v = Vec::new();
    for (i, s) in m.seqs.iter().enumerate() {
        if let Some(d) = s {
            push_params(
                &mut v,
                Slot::Sequencer(i as u8),
                d.name.to_string(),
                d.params,
            );
        }
    }
    push_params(
        &mut v,
        Slot::Instrument,
        m.inst.name.to_string(),
        m.inst.params,
    );
    if let Kind::Voiced { spec, .. } = m.inst.kind {
        let host = |i: usize| Target {
            slot: Slot::Host,
            param: i as u16,
            module: "ENV".to_string(),
            name: HOST_PARAMS[i].name,
        };
        if spec.env == EnvPolicy::Host {
            for i in [ENV_ATTACK, ENV_DECAY, ENV_SUSTAIN, ENV_RELEASE] {
                v.push(host(i));
            }
        }
        v.push(host(GLIDE));
    }
    for (i, d) in m.mods.iter().enumerate().take(for_slot) {
        if let Some(d) = d {
            push_params(
                &mut v,
                Slot::Modulator(i as u8),
                format!("~{}", i + 1),
                d.params,
            );
        }
    }
    v.truncate(MAX_TARGETS);
    v
}

/// Choice index (for the `TARGET` param) of `(slot, param)` in `table`, 0 if absent.
pub fn choice_of(table: &[Target], slot: Slot, param: u16) -> usize {
    table
        .iter()
        .position(|t| t.slot == slot && t.param == param)
        .map_or(0, |i| i + 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use oqo_module::{Curve, KeyLayout, PageDesc, Polarity, Unit, VoiceSpec};

    static P: [ParamDesc; 3] = [
        ParamDesc::continuous("a", "A", 0.0, 1.0, Curve::Linear, Unit::None, 0.5),
        ParamDesc::stepped("s", "S", &["X", "Y"], 0),
        ParamDesc::bipolar("b", "B", 1.0, Curve::Linear, Unit::None),
    ];
    static PG: [PageDesc; 1] = [PageDesc {
        title: "P",
        params: &[0, 1, 2],
    }];
    const fn desc(name: &'static str, kind: Kind) -> ModuleDesc {
        ModuleDesc {
            id: name,
            name,
            kind,
            params: &P,
            pages: &PG,
            action: None,
            presets: &[],
            telemetry: &[],
        }
    }
    static INST: ModuleDesc = desc(
        "INST",
        Kind::Voiced {
            spec: VoiceSpec {
                max_voices: 2,
                default_voices: 2,
                env: EnvPolicy::Host,
            },
            keys: KeyLayout::Isomorphic,
        },
    );
    static SEQ: ModuleDesc = desc("SEQ", Kind::Sequencer);
    static LFO: ModuleDesc = desc(
        "LFO",
        Kind::Modulator {
            polarity: Polarity::Bipolar,
            sidechain: false,
        },
    );

    #[test]
    fn table_is_in_signal_order_skips_stepped_and_only_lower_modulators() {
        let m = Modules {
            inst: &INST,
            seqs: [Some(&SEQ), None],
            mods: [Some(&LFO); 3],
        };
        let names = |j| {
            targets(&m, j)
                .iter()
                .map(|t| format!("{}.{}", t.module, t.name))
                .collect::<Vec<_>>()
        };
        let base = [
            "SEQ.A",
            "SEQ.B",
            "INST.A",
            "INST.B",
            "ENV.ATTACK",
            "ENV.DECAY",
            "ENV.SUSTAIN",
            "ENV.RELEASE",
            "ENV.GLIDE",
        ];
        assert_eq!(names(0), base);
        let mut two: Vec<String> = base.iter().map(|s| s.to_string()).collect();
        two.extend(["~1.A", "~1.B"].map(String::from));
        assert_eq!(names(1), two);
        assert_eq!(
            names(2).len(),
            base.len() + 4,
            "modulator 3 can aim at 1 and 2"
        );
        // base entries keep their choice index whatever the slot
        let t0 = targets(&m, 0);
        let t2 = targets(&m, 2);
        assert_eq!(t0[..], t2[..t0.len()]);
        assert_eq!(choice_of(&t0, Slot::Instrument, 2), 4);
        assert_eq!(
            choice_of(&t0, Slot::Instrument, 1),
            0,
            "stepped: not a target"
        );
    }
}
