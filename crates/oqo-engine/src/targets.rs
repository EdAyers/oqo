//! What a modulator can aim at: the track's *target table*. The engine (to apply
//! modulation), the session (to turn a touched strip into a target) and the screen
//! (the picker) all build the same table from the same descriptors, so a `TARGET`
//! host param (choice 0 = OFF, choice `k` = entry `k - 1`) means the same everywhere.
//!
//! Order is signal order: the shape and play sequencers, the instrument, the host's
//! envelope (and glide), the effects (colour, space, glue), then the params of the
//! lower-numbered modulators. Modulator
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
    /// The effect slots: colour, space, then the master's glue.
    pub fx: [Option<&'a ModuleDesc>; 3],
    pub mods: [Option<&'a ModuleDesc>; MODS],
}

impl<'a> Modules<'a> {
    /// The descriptor behind a slot (`None` = empty slot or not a module slot).
    pub fn desc_of(&self, slot: Slot) -> Option<&'a ModuleDesc> {
        match slot {
            Slot::Instrument => Some(self.inst),
            Slot::Sequencer(i) => self.seqs.get(i as usize).copied().flatten(),
            Slot::Colour => self.fx[0],
            Slot::Space => self.fx[1],
            Slot::Master => self.fx[2],
            Slot::Modulator(i) => self.mods.get(i as usize).copied().flatten(),
            _ => None,
        }
    }
}

/// Calls `f(slot, param index, descriptor)` for every entry of the table for modulator
/// slot `for_slot`, in order, at most [`MAX_TARGETS`]. Allocation-free (the engine
/// rebuilds its tables on the audio thread when a module is swapped).
pub fn visit(m: &Modules, for_slot: usize, f: &mut dyn FnMut(Slot, u16, &'static ParamDesc)) {
    let mut n = 0;
    let mut put = |slot: Slot, i: usize, d: &'static ParamDesc| {
        if d.modulatable && n < MAX_TARGETS {
            n += 1;
            f(slot, i as u16, d);
        }
    };
    for (i, s) in m.seqs.iter().enumerate() {
        if let Some(d) = s {
            for (k, p) in d.params.iter().enumerate() {
                put(Slot::Sequencer(i as u8), k, p);
            }
        }
    }
    for (k, p) in m.inst.params.iter().enumerate() {
        put(Slot::Instrument, k, p);
    }
    if let Kind::Voiced { spec, .. } = m.inst.kind {
        if spec.env == EnvPolicy::Host {
            for i in [ENV_ATTACK, ENV_DECAY, ENV_SUSTAIN, ENV_RELEASE] {
                put(Slot::Host, i, &HOST_PARAMS[i]);
            }
        }
        put(Slot::Host, GLIDE, &HOST_PARAMS[GLIDE]);
    }
    for (slot, d) in [Slot::Colour, Slot::Space, Slot::Master]
        .into_iter()
        .zip(m.fx)
    {
        if let Some(d) = d {
            for (k, p) in d.params.iter().enumerate() {
                put(slot, k, p);
            }
        }
    }
    for (i, d) in m.mods.iter().enumerate().take(for_slot) {
        if let Some(d) = d {
            for (k, p) in d.params.iter().enumerate() {
                put(Slot::Modulator(i as u8), k, p);
            }
        }
    }
}

/// The table for modulator slot `for_slot` (at most [`MAX_TARGETS`] entries).
pub fn targets(m: &Modules, for_slot: usize) -> Vec<Target> {
    let mut v = Vec::new();
    visit(m, for_slot, &mut |slot, param, d| {
        let module = match slot {
            Slot::Host => "ENV".to_string(),
            Slot::Modulator(i) => format!("~{}", i + 1),
            s => m.desc_of(s).map_or(String::new(), |d| d.name.to_string()),
        };
        v.push(Target {
            slot,
            param,
            module,
            name: d.name,
        });
    });
    v
}

/// Where a `TARGET` choice goes when the modules change: the entry of the new table of
/// the same slot whose param has the same id (else OFF = 0). The engine and the session
/// both call this on the same descriptors, so they agree without a message.
pub fn remap_choice(old: &Modules, new: &Modules, for_slot: usize, choice: usize) -> usize {
    let Some(k) = choice.checked_sub(1) else {
        return 0;
    };
    let mut hit: Option<(Slot, &'static str)> = None;
    let mut i = 0;
    visit(old, for_slot, &mut |slot, _, d| {
        if i == k {
            hit = Some((slot, d.id));
        }
        i += 1;
    });
    let Some((want_slot, want_id)) = hit else {
        return 0;
    };
    let (mut found, mut i) = (0, 0);
    visit(new, for_slot, &mut |slot, _, d| {
        i += 1;
        if found == 0 && slot == want_slot && d.id == want_id {
            found = i;
        }
    });
    found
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
            about: "",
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
            fx: [None; 3],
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
