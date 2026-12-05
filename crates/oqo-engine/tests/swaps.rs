//! Effect slots and live swaps, tested with tiny modules so every effect is the host's:
//! sine instruments, a gain effect, a polarity flip (the worst case for a click), a
//! counter (is a silent effect skipped?), a sequencer that sounds notes of its own.

use oqo_engine::{Engine, Shared};
use oqo_module::*;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const SR: f32 = 48_000.0;

struct NoView;
impl View for NoView {
    fn draw(&mut self, _: &ViewCtx, _: &mut dyn Canvas) {}
}
fn nv() -> Box<dyn View> {
    Box::new(NoView)
}

// ------------------------------------------------------------------ instruments

static INST_PARAMS_A: [ParamDesc; 2] = [
    ParamDesc::continuous("amp", "AMP", 0.0, 1.0, Curve::Linear, Unit::None, 0.4),
    ParamDesc::continuous("color", "COLOR", 0.0, 1.0, Curve::Linear, Unit::None, 0.5),
];
static INST_PARAMS_B: [ParamDesc; 2] = [
    ParamDesc::continuous("color", "COLOR", 0.0, 1.0, Curve::Linear, Unit::None, 0.5),
    ParamDesc::continuous("other", "OTHER", 0.0, 1.0, Curve::Linear, Unit::None, 0.9),
];
static INST_PAGES: [PageDesc; 1] = [PageDesc {
    title: "MAIN",
    params: &[0, 1],
}];
const fn inst_desc(id: &'static str, params: &'static [ParamDesc], voices: u8) -> ModuleDesc {
    ModuleDesc {
        about: "",
        id,
        name: id,
        kind: Kind::Voiced {
            spec: VoiceSpec {
                max_voices: voices,
                default_voices: voices,
                env: EnvPolicy::Host,
            },
            keys: KeyLayout::Isomorphic,
        },
        params,
        pages: &INST_PAGES,
        action: None,
        presets: &[],
        telemetry: &[],
    }
}
static DESC_A: ModuleDesc = inst_desc("inst-a", &INST_PARAMS_A, 4);
static DESC_B: ModuleDesc = inst_desc("inst-b", &INST_PARAMS_B, 2);

/// A sine at the note's pitch; `PHASE0` makes the two instruments differ.
struct Sine<const PHASE0: u32>(f32);
impl<const PHASE0: u32> Voice for Sine<PHASE0> {
    fn start(&mut self, _: &VoiceStart, _: &VoiceCtx) {
        self.0 = PHASE0 as f32 / 8.0;
    }
    fn process(&mut self, ctx: &VoiceCtx, out: &mut Stereo, _: &mut Telemetry) -> VoiceStatus {
        for i in 0..ctx.frames {
            let hz = 440.0 * ((ctx.pitch.at(i, ctx.frames) - 69.0) / 12.0).exp2();
            self.0 = (self.0 + hz / ctx.sample_rate).fract();
            let y = (self.0 * std::f32::consts::TAU).sin() * 0.5;
            out.l[i] += y;
            out.r[i] += y;
        }
        VoiceStatus::Active
    }
    fn reset(&mut self) {}
}
fn entry_a() -> ModuleEntry {
    ModuleEntry {
        desc: &DESC_A,
        create: |_| ModuleInstance::Voiced((0..4).map(|_| Box::new(Sine::<0>(0.0)) as _).collect()),
        view: nv,
    }
}
fn entry_b() -> ModuleEntry {
    ModuleEntry {
        desc: &DESC_B,
        create: |_| ModuleInstance::Voiced((0..2).map(|_| Box::new(Sine::<3>(0.0)) as _).collect()),
        view: nv,
    }
}

// ------------------------------------------------------------------ effects

static FX_GAIN_PARAMS: [ParamDesc; 1] = [ParamDesc::continuous(
    "gain",
    "GAIN",
    0.0,
    2.0,
    Curve::Linear,
    Unit::None,
    1.0,
)];
static FX_PAGES: [PageDesc; 1] = [PageDesc {
    title: "FX",
    params: &[0],
}];
const fn fx_desc(id: &'static str, slot: EffectSlot, params: &'static [ParamDesc]) -> ModuleDesc {
    ModuleDesc {
        about: "",
        id,
        name: id,
        kind: Kind::Effect { slot },
        params,
        pages: &FX_PAGES,
        action: None,
        presets: &[],
        telemetry: &[],
    }
}
static GAIN_COLOUR: ModuleDesc = fx_desc("gain-c", EffectSlot::Colour, &FX_GAIN_PARAMS);
static GAIN_SPACE: ModuleDesc = fx_desc("gain-s", EffectSlot::Space, &FX_GAIN_PARAMS);
static FLIP_COLOUR: ModuleDesc = fx_desc("flip-c", EffectSlot::Colour, &FX_GAIN_PARAMS);
static GAIN_GLUE: ModuleDesc = fx_desc("gain-g", EffectSlot::Glue, &FX_GAIN_PARAMS);
static COUNT_SPACE: ModuleDesc = fx_desc("count-s", EffectSlot::Space, &FX_GAIN_PARAMS);
// a different param id: a modulator aimed at `gain` cannot follow it here
static ODD_PARAMS: [ParamDesc; 1] = [ParamDesc::continuous(
    "odd",
    "ODD",
    0.0,
    2.0,
    Curve::Linear,
    Unit::None,
    1.0,
)];
static ODD_COLOUR: ModuleDesc = fx_desc("odd-c", EffectSlot::Colour, &ODD_PARAMS);

/// `y = x * gain * SIGN`.
struct Gain<const NEG: bool>;
impl<const NEG: bool> Effect for Gain<NEG> {
    fn process(
        &mut self,
        ctx: &ProcessCtx,
        p: &ParamBlock,
        _: &[ActionEvent],
        io: &mut Stereo,
        _: &mut Telemetry,
    ) {
        for i in 0..ctx.frames {
            let g = p.ramp(0).at(i, ctx.frames) * if NEG { -1.0 } else { 1.0 };
            io.l[i] *= g;
            io.r[i] *= g;
        }
    }
    fn reset(&mut self) {}
}

static CALLS: AtomicUsize = AtomicUsize::new(0);
/// Counts `process` calls; claims to be silent (it holds nothing).
struct Count;
impl Effect for Count {
    fn process(
        &mut self,
        _: &ProcessCtx,
        _: &ParamBlock,
        _: &[ActionEvent],
        _: &mut Stereo,
        _: &mut Telemetry,
    ) {
        CALLS.fetch_add(1, Ordering::Relaxed);
    }
    fn reset(&mut self) {}
    fn silent(&self) -> bool {
        true
    }
}

fn fx_entry(desc: &'static ModuleDesc) -> ModuleEntry {
    ModuleEntry {
        desc,
        create: |_| ModuleInstance::Effect(Box::new(Gain::<false>)),
        view: nv,
    }
}
fn flip_entry() -> ModuleEntry {
    ModuleEntry {
        desc: &FLIP_COLOUR,
        create: |_| ModuleInstance::Effect(Box::new(Gain::<true>)),
        view: nv,
    }
}
fn count_entry() -> ModuleEntry {
    ModuleEntry {
        desc: &COUNT_SPACE,
        create: |_| ModuleInstance::Effect(Box::new(Count)),
        view: nv,
    }
}

// ------------------------------------------------------------------ a sequencer with notes of its own

static SEQ: ModuleDesc = ModuleDesc {
    about: "",
    id: "seq",
    name: "SEQ",
    kind: Kind::Sequencer,
    params: &FX_GAIN_PARAMS,
    pages: &FX_PAGES,
    action: None,
    presets: &[],
    telemetry: &[],
};
/// Plays every key one degree up, as ids of its own (`id | 1<<40`).
struct Up;
impl Sequencer for Up {
    fn process(
        &mut self,
        _: &ProcessCtx,
        _: &ParamBlock,
        notes: &[NoteEvent],
        _: &[ActionEvent],
        out: &mut EventSink,
        _: &mut Telemetry,
    ) {
        for e in notes {
            match e.msg {
                NoteMsg::On {
                    id,
                    degree,
                    chroma,
                    velocity,
                    mods,
                } => {
                    out.push(NoteEvent {
                        offset: e.offset,
                        msg: NoteMsg::On {
                            id: NoteId(id.0 | 1 << 40),
                            degree: degree + 1,
                            chroma,
                            velocity,
                            mods,
                        },
                    });
                }
                NoteMsg::Off { id } => {
                    out.push(NoteEvent {
                        offset: e.offset,
                        msg: NoteMsg::Off {
                            id: NoteId(id.0 | 1 << 40),
                        },
                    });
                }
                _ => {}
            }
        }
    }
    fn reset(&mut self) {}
}
fn seq_entry() -> ModuleEntry {
    ModuleEntry {
        desc: &SEQ,
        create: |_| ModuleInstance::Sequencer(Box::new(Up)),
        view: nv,
    }
}

// ------------------------------------------------------------------ a modulator

static MOD: ModuleDesc = ModuleDesc {
    about: "",
    id: "const",
    name: "CONST",
    kind: Kind::Modulator {
        polarity: Polarity::Bipolar,
        sidechain: false,
    },
    params: &FX_GAIN_PARAMS,
    pages: &FX_PAGES,
    action: None,
    presets: &[],
    telemetry: &[],
};
/// Returns its GAIN param minus 1 (so the default is 0).
struct Constant;
impl Modulator for Constant {
    fn process(
        &mut self,
        _: &ProcessCtx,
        p: &ParamBlock,
        _: &[NoteEvent],
        _: Option<&Stereo>,
        _: &[ActionEvent],
        _: &mut Telemetry,
    ) -> f32 {
        p.get(0) - 1.0
    }
    fn reset(&mut self) {}
}
fn mod_entry() -> ModuleEntry {
    ModuleEntry {
        desc: &MOD,
        create: |_| ModuleInstance::Modulator(Box::new(Constant)),
        view: nv,
    }
}

// ------------------------------------------------------------------ helpers

fn engine() -> (Engine, Arc<Shared>) {
    let (mut e, sh) = Engine::new(SR, 1, &entry_a()).unwrap();
    // a held note that does not decay away: the tests look at what is there to hear
    let s = &oqo_engine::host_params::HOST_PARAMS[oqo_engine::host_params::ENV_SUSTAIN];
    e.push_command(Command::SetParam {
        addr: ParamAddr {
            track: 0,
            slot: Slot::Host,
            param: oqo_engine::host_params::ENV_SUSTAIN as u16,
        },
        norm: s.to_norm(1.0),
        at: Some(0),
    });
    (e, sh)
}

fn on(id: u64, degree: i16, at: u64) -> Command {
    Command::Note {
        track: 0,
        msg: NoteMsg::On {
            id: NoteId(id),
            degree,
            chroma: 0,
            velocity: 1.0,
            mods: Mods::default(),
        },
        at: Some(at),
    }
}

fn norms(v: &[f32]) -> [f32; MAX_SWAP_PARAMS] {
    let mut a = [0.0; MAX_SWAP_PARAMS];
    a[..v.len()].copy_from_slice(v);
    a
}

fn swap(slot: Slot, e: &ModuleEntry, params: &[f32], at: u64) -> Command {
    let module = (e.create)(&InitCtx {
        sample_rate: SR,
        seed: 7,
    });
    Command::Swap {
        track: 0,
        slot,
        desc: e.desc,
        module,
        params_norm: norms(params),
        at: Some(at),
    }
}

fn render(e: &mut Engine, n: usize, chunk: usize) -> Vec<f32> {
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    for (a, b) in l.chunks_mut(chunk).zip(r.chunks_mut(chunk)) {
        e.process(a, b);
    }
    l
}

/// The biggest sample-to-sample step in `x[a..b]`: a click is a step far above what the
/// signal itself does.
fn max_step(x: &[f32], a: usize, b: usize) -> f32 {
    x[a..b]
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0, f32::max)
}

fn drain(e: &mut Engine) -> Vec<ModuleInstance> {
    let mut v = Vec::new();
    while let Some(r) = e.poll_reply() {
        if let Reply::Retired(m) = r {
            v.push(m);
        }
    }
    v
}

fn kinds(v: &[ModuleInstance]) -> Vec<&'static str> {
    v.iter()
        .map(|m| match m {
            ModuleInstance::Sequencer(_) => "seq",
            ModuleInstance::Voiced(_) => "voiced",
            ModuleInstance::Effect(_) => "effect",
            ModuleInstance::Modulator(_) => "mod",
            _ => "?",
        })
        .collect()
}

// ------------------------------------------------------------------ tests

#[test]
fn empty_effect_slots_are_a_bypass_bit_for_bit() {
    let run = |with_fx: bool| {
        let (mut e, _) = engine();
        if with_fx {
            // present in the slots but at unity gain would not be bit-identical in general;
            // what must be identical is a swap *back to empty* once the fade is over
            e.push_command(swap(Slot::Colour, &fx_entry(&GAIN_COLOUR), &[0.25], 0));
            e.push_command(Command::Clear {
                track: 0,
                slot: Slot::Colour,
                at: Some(4000),
            });
        }
        e.push_command(on(1, 0, 10));
        e.push_command(on(2, 2, 11000));
        render(&mut e, 30_000, 64)
    };
    let (plain, with) = (run(false), run(true));
    // after the fade to dry (20 ms after sample 4000) the two are the same bits
    assert!(
        plain[6000..] == with[6000..],
        "bits differ after the fade to dry"
    );
    assert!(
        plain[1000..3000] != with[1000..3000],
        "the effect was audible"
    );
}

#[test]
fn an_effect_swap_crossfades_without_a_click_and_a_hard_cut_would_click() {
    // a polarity flip at a loud moment is the worst case: a hard switch steps by 2x the signal
    let (mut e, _) = engine();
    e.push_command(on(1, 0, 0));
    e.push_command(swap(Slot::Colour, &fx_entry(&GAIN_COLOUR), &[0.5], 6000));
    e.push_command(swap(Slot::Colour, &flip_entry(), &[0.5], 12_000));
    e.push_command(swap(Slot::Colour, &fx_entry(&ODD_COLOUR), &[0.5], 18_000));
    let x = render(&mut e, 30_000, 64);
    let steady = max_step(&x, 3000, 5900);
    assert!(steady > 0.002, "the reference signal moves: {steady}");
    for (name, at) in [
        ("none>gain", 6000),
        ("gain>flip", 12_000),
        ("flip>odd", 18_000),
    ] {
        let step = max_step(&x, at - 50, at + 1500);
        assert!(
            step < 3.0 * steady,
            "{name}: biggest step {step} vs {steady} in steady state"
        );
    }
    // the same flip done as a hard cut (what a naive swap does) is far above that:
    let mut hard = x.clone();
    for v in &mut hard[12_000..] {
        *v = -*v;
    }
    assert!(
        max_step(&hard, 11_990, 12_100) > 3.0 * steady,
        "the click detector bites on a hard cut"
    );
}

#[test]
fn every_swap_and_clear_runs_without_allocating_or_freeing_and_the_old_comes_back() {
    let (mut e, _) = engine();
    e.push_command(Command::Note {
        track: 0,
        msg: NoteMsg::On {
            id: NoteId(1),
            degree: 0,
            chroma: 0,
            velocity: 1.0,
            mods: Mods::default(),
        },
        at: Some(0),
    });
    // built here, on the "control thread"
    let cmds: Vec<Command> = vec![
        swap(Slot::Colour, &fx_entry(&GAIN_COLOUR), &[0.5], 1000),
        swap(Slot::Space, &fx_entry(&GAIN_SPACE), &[0.5], 1500),
        swap(Slot::Master, &fx_entry(&GAIN_GLUE), &[0.5], 2000),
        swap(Slot::Sequencer(0), &seq_entry(), &[0.5], 2500),
        swap(Slot::Sequencer(1), &seq_entry(), &[0.5], 3000),
        swap(Slot::Modulator(0), &mod_entry(), &[0.5], 3500),
        swap(Slot::Instrument, &entry_b(), &[0.5, 0.5], 40_000),
        // a second round replaces what is there, and the last ones empty the slots
        swap(Slot::Colour, &flip_entry(), &[0.5], 60_000),
        swap(Slot::Sequencer(0), &seq_entry(), &[0.5], 61_000),
        swap(Slot::Modulator(0), &mod_entry(), &[0.5], 62_000),
        swap(Slot::Instrument, &entry_a(), &[0.5, 0.5], 80_000),
        Command::Clear {
            track: 0,
            slot: Slot::Colour,
            at: Some(100_000),
        },
        Command::Clear {
            track: 0,
            slot: Slot::Space,
            at: Some(100_100),
        },
        Command::Clear {
            track: 0,
            slot: Slot::Master,
            at: Some(100_200),
        },
        Command::Clear {
            track: 0,
            slot: Slot::Sequencer(0),
            at: Some(100_300),
        },
        Command::Clear {
            track: 0,
            slot: Slot::Sequencer(1),
            at: Some(100_400),
        },
    ];
    let n_cmds = cmds.len();
    let (mut l, mut r) = ([0.0f32; 64], [0.0f32; 64]);
    let mut retired = Vec::new();
    let mut it = cmds.into_iter();
    // the whole run, pushing the swaps included, under the allocation guard (which also
    // forbids frees: the old modules must not be dropped here)
    assert_no_alloc::assert_no_alloc(|| {
        for c in it.by_ref() {
            e.push_command(c);
        }
        for _ in 0..(130_000 / 64) {
            e.process(&mut l, &mut r);
        }
    });
    drop(it);
    while let Some(Reply::Retired(m)) = e.poll_reply() {
        retired.push(m);
    }
    // 16 commands: 1 old each, except the first fill of each empty effect/sequencer slot (5 fills
    // return nothing) and the modulator slot (empty too): colour/space/master/seq0/seq1/mod0
    // fills = 6; instrument swap x2 = 2 voiced; replace colour, seq0, mod0 = 3; clears of 5 = 5
    let k = kinds(&retired);
    assert_eq!(retired.len(), 2 + 3 + 5, "{k:?} of {n_cmds} commands");
    assert_eq!(k.iter().filter(|s| **s == "voiced").count(), 2);
    // the colour replace and the three effect clears
    assert_eq!(k.iter().filter(|s| **s == "effect").count(), 4);
    drop(retired); // freed here, off the audio thread
    assert!(e.poll_reply().is_none(), "nothing was dropped or rejected");
}

#[test]
fn held_notes_move_to_the_new_instrument_and_params_carry_over() {
    let (mut e, sh) = engine();
    e.push_command(on(1, 0, 0));
    e.push_command(on(2, 4, 0));
    e.push_command(Command::SetParam {
        addr: ParamAddr {
            track: 0,
            slot: Slot::Instrument,
            param: 1,
        },
        norm: 0.8,
        at: Some(0),
    });
    render(&mut e, 10_000, 64);
    // B's params are [color, other]: color carried over (0.8), other is its own
    e.enable_tap(16);
    e.push_command(swap(Slot::Instrument, &entry_b(), &[0.8, 0.25], 10_000));
    let x = render(&mut e, 20_000, 64);
    assert_eq!(e.desc().id, "inst-b");
    let snap = sh.snapshot(2, 11);
    assert!((snap.params[0] - 0.8).abs() < 1e-5 && (snap.params[1] - 0.25).abs() < 1e-5);
    let ons = e
        .tap()
        .iter()
        .filter(|(_, m)| matches!(m, NoteMsg::On { .. }))
        .count();
    assert_eq!(
        ons, 2,
        "both held keys were replayed into the new instrument"
    );
    let rms =
        |a: usize, b: usize| (x[a..b].iter().map(|v| v * v).sum::<f32>() / (b - a) as f32).sqrt();
    assert!(rms(15_000, 20_000) > 0.05, "the new instrument sounds");
    // B has 2 voices, A had 4: the 2 held notes fit
    assert_eq!(e.active_voices(), 2);
}

#[test]
fn an_instrument_swap_is_click_free_with_notes_held() {
    let (mut e, _) = engine();
    e.push_command(on(1, 0, 0));
    e.push_command(on(2, 3, 0));
    e.push_command(swap(Slot::Instrument, &entry_b(), &[0.5, 0.5], 8000));
    e.push_command(swap(Slot::Instrument, &entry_a(), &[0.5, 0.5], 16_000));
    let x = render(&mut e, 26_000, 64);
    let steady = max_step(&x, 3000, 7900);
    for at in [8000, 16_000] {
        let step = max_step(&x, at - 50, at + 1500);
        assert!(
            step < 2.5 * steady,
            "swap at {at}: {step} vs steady {steady}"
        );
    }
}

#[test]
fn a_sequencer_swap_releases_what_the_old_one_had_sounding() {
    let (mut e, _) = engine();
    e.enable_tap(64);
    e.push_command(swap(Slot::Sequencer(0), &seq_entry(), &[0.5], 0));
    e.push_command(on(1, 0, 100));
    // swap while the key is held: the old module's note (id | 1<<40) must be released, and
    // the new module is told about the held key so it sounds its own note
    e.push_command(swap(Slot::Sequencer(0), &seq_entry(), &[0.5], 5000));
    render(&mut e, 10_000, 64);
    let tap = e.tap();
    let (mut sounding, mut offs) = (Vec::new(), 0);
    for (_, m) in tap {
        match m {
            NoteMsg::On { id, .. } => sounding.push(*id),
            NoteMsg::Off { id } => {
                offs += 1;
                assert!(
                    sounding.contains(id),
                    "an Off for a note that never started"
                );
            }
            _ => {}
        }
    }
    assert!(
        offs >= 1,
        "the old module's note was force-released: {tap:?}"
    );
    assert!(e.active_voices() >= 1, "the new module's note sounds");
    // clearing the slot releases again, nothing hangs
    e.push_command(Command::Clear {
        track: 0,
        slot: Slot::Sequencer(0),
        at: Some(10_000),
    });
    render(&mut e, 5_000, 64);
    let ons = e
        .tap()
        .iter()
        .filter(|(_, m)| matches!(m, NoteMsg::On { .. }))
        .count();
    let offs = e
        .tap()
        .iter()
        .filter(|(_, m)| matches!(m, NoteMsg::Off { .. }))
        .count();
    // the key (id 1) still being held replays as a pass-through note: ons = offs + 1
    assert_eq!(ons, offs + 1, "{:?}", e.tap());
}

#[test]
fn modulator_swap_lerps_and_remaps_targets_by_param_id() {
    let (mut e, sh) = engine();
    e.set_modulator(0, &mod_entry(), 1).unwrap();
    e.push_command(swap(Slot::Colour, &fx_entry(&GAIN_COLOUR), &[0.5], 0));
    render(&mut e, 128, 64);
    // aim the modulator at the colour effect's GAIN
    e.push_command(Command::SetMod {
        track: 0,
        slot: 0,
        target: Some(ParamAddr {
            track: 0,
            slot: Slot::Colour,
            param: 0,
        }),
        depth: 0.5,
    });
    render(&mut e, 2000, 64);
    let p = |sh: &Shared| sh.snapshot(2, 11).fx[0].params[0];
    // the modulator's value is 0 (GAIN default 1 -> 0): effective = base only
    let base = p(&sh);
    assert!((base - 0.5 * 2.0).abs() < 0.01, "{base}");
    // swap the colour effect for another with the same param id: the target stays
    e.push_command(swap(Slot::Colour, &flip_entry(), &[0.5], 2000));
    render(&mut e, 4000, 64);
    e.push_command(Command::SetParam {
        addr: ParamAddr {
            track: 0,
            slot: Slot::Modulator(0),
            param: 0,
        },
        norm: 1.0,
        at: Some(6000),
    });
    render(&mut e, 6000, 64);
    let moved = p(&sh);
    assert!(
        moved > base + 0.1,
        "the modulator still drives GAIN after the swap: {moved}"
    );
    // swap for one whose param has a different id: the target goes OFF
    e.push_command(swap(Slot::Colour, &fx_entry(&ODD_COLOUR), &[0.5], 12_000));
    render(&mut e, 8000, 64);
    let odd = p(&sh);
    assert!(
        (odd - 1.0).abs() < 0.01,
        "ODD sits at its base, unmodulated: {odd}"
    );
    drop(drain(&mut e));
}

#[test]
fn clearing_a_modulator_returns_it_and_unplugs_its_target() {
    let (mut e, sh) = engine();
    e.set_modulator(0, &mod_entry(), 1).unwrap();
    e.push_command(swap(Slot::Colour, &fx_entry(&GAIN_COLOUR), &[0.5], 0));
    render(&mut e, 128, 64);
    let t = oqo_engine::host_params::mod_target(0) as u16;
    e.push_command(Command::SetParam {
        addr: ParamAddr {
            track: 0,
            slot: Slot::Host,
            param: t,
        },
        norm: oqo_engine::host_params::HOST_PARAMS[t as usize].to_norm(1.0),
        at: None,
    });
    render(&mut e, 640, 64);
    let target = |sh: &Shared| {
        sh.snapshot(2, oqo_engine::host_params::HOST_PARAMS.len())
            .host_params[t as usize]
    };
    assert_eq!(target(&sh).round(), 1.0);
    e.push_command(Command::Clear {
        track: 0,
        slot: Slot::Modulator(0),
        at: None,
    });
    render(&mut e, 640, 64);
    assert_eq!(target(&sh).round(), 0.0, "TARGET is OFF");
    let mut back = Vec::new();
    while let Some(r) = e.poll_reply() {
        match r {
            Reply::Retired(m) => back.push(m),
            _ => panic!("the clear was dropped"),
        }
    }
    assert_eq!(kinds(&back), ["mod"], "the module comes back, not freed");
    // and a modulator can be put in the empty slot again
    e.push_command(swap(Slot::Modulator(0), &mod_entry(), &[], 0));
    render(&mut e, 640, 64);
    assert!(
        drain(&mut e).is_empty(),
        "the swap into the empty slot took"
    );
}

#[test]
fn a_silent_effect_is_not_run_on_silent_input_and_is_run_when_there_is_sound() {
    let (mut e, _) = engine();
    e.push_command(swap(Slot::Space, &count_entry(), &[0.5], 0));
    CALLS.store(0, Ordering::Relaxed);
    render(&mut e, 6400, 64); // fade (20 ms) runs it, then silence: skipped
    let during_fade = CALLS.load(Ordering::Relaxed);
    assert!(during_fade <= 16, "{during_fade}");
    render(&mut e, 6400, 64);
    assert_eq!(
        CALLS.load(Ordering::Relaxed),
        during_fade,
        "skipped on silent input"
    );
    e.push_command(on(1, 0, 0));
    render(&mut e, 6400, 64);
    assert!(
        CALLS.load(Ordering::Relaxed) > during_fade + 50,
        "runs when there is sound"
    );
}

#[test]
fn a_rejected_swap_returns_the_module_instead_of_dropping_it() {
    let (mut e, _) = engine();
    // a colour effect into the space slot: wrong slot kind
    let c = swap(Slot::Space, &fx_entry(&GAIN_COLOUR), &[0.5], 0);
    assert_no_alloc::assert_no_alloc(|| {
        e.push_command(c);
        let (mut l, mut r) = ([0.0f32; 64], [0.0f32; 64]);
        for _ in 0..4 {
            e.process(&mut l, &mut r);
        }
    });
    let mut got = Vec::new();
    while let Some(r) = e.poll_reply() {
        got.push(r);
    }
    assert!(
        got.iter()
            .any(|r| matches!(r, Reply::Retired(ModuleInstance::Effect(_))))
    );
}

#[test]
fn glue_slot_sits_after_the_master_gain_and_effect_params_are_addressable() {
    let (mut e, sh) = engine();
    e.push_command(swap(Slot::Master, &fx_entry(&GAIN_GLUE), &[0.25], 0));
    e.push_command(on(1, 0, 0));
    let with = render(&mut e, 9000, 64);
    let (mut e2, _) = engine();
    e2.push_command(on(1, 0, 0));
    let without = render(&mut e2, 9000, 64);
    let peak = |x: &[f32]| x[4000..].iter().fold(0.0f32, |m, v| m.max(v.abs()));
    // GAIN norm 0.25 = plain 0.5: the signal is halved before the soft clip
    assert!(
        peak(&with) < 0.6 * peak(&without),
        "{} {}",
        peak(&with),
        peak(&without)
    );
    // set it through a SetParam on Slot::Master
    e.push_command(Command::SetParam {
        addr: ParamAddr {
            track: 0,
            slot: Slot::Master,
            param: 0,
        },
        norm: 1.0,
        at: None,
    });
    render(&mut e, 9000, 64);
    assert!((sh.snapshot(2, 11).fx[2].params[0] - 2.0).abs() < 0.01);
}
