//! Host behaviour, tested with a trivial module (a DC "voice" scaled by a
//! GAIN param) so every effect is attributable to the host, not to DSP.

use oqo_engine::Engine;
use oqo_engine::host_params::{ENV_ATTACK, ENV_RELEASE, ENV_SUSTAIN};
use oqo_module::*;

#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const SR: f32 = 48_000.0;

static PARAMS: [ParamDesc; 1] = [ParamDesc::continuous(
    "gain",
    "GAIN",
    0.0,
    4.0,
    Curve::Linear,
    Unit::None,
    1.0,
)];
static PAGES: [PageDesc; 1] = [PageDesc {
    title: "MAIN",
    params: &[0],
}];
static DESC: ModuleDesc = ModuleDesc {
    about: "",
    id: "test",
    name: "TEST",
    kind: Kind::Voiced {
        spec: VoiceSpec {
            max_voices: 3,
            default_voices: 2,
            env: EnvPolicy::Host,
        },
        keys: KeyLayout::Isomorphic,
    },
    params: &PARAMS,
    pages: &PAGES,
    action: None,
    presets: &[],
    telemetry: &[],
};

struct V;
impl Voice for V {
    fn start(&mut self, _: &VoiceStart, _: &VoiceCtx) {}
    fn process(&mut self, ctx: &VoiceCtx, out: &mut Stereo, tel: &mut Telemetry) -> VoiceStatus {
        for i in 0..ctx.frames {
            let g = ctx.params.ramp(0).at(i, ctx.frames);
            out.l[i] += g;
            out.r[i] += g;
        }
        tel.words[ctx.index] = ctx.pitch.to;
        VoiceStatus::Active
    }
    fn reset(&mut self) {}
}
struct NoView;
impl View for NoView {
    fn draw(&mut self, _: &ViewCtx, _: &mut dyn Canvas) {}
}
fn entry() -> ModuleEntry {
    ModuleEntry {
        desc: &DESC,
        create: |_| ModuleInstance::Voiced((0..3).map(|_| Box::new(V) as Box<dyn Voice>).collect()),
        view: || Box::new(NoView),
    }
}

fn engine() -> (Engine, std::sync::Arc<oqo_engine::Shared>) {
    Engine::new(SR, 1, &entry()).unwrap()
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
fn off(id: u64, at: u64) -> Command {
    Command::Note {
        track: 0,
        msg: NoteMsg::Off { id: NoteId(id) },
        at: Some(at),
    }
}
fn host_param(i: u16, plain: f32) -> Command {
    let d = &oqo_engine::host_params::HOST_PARAMS[i as usize];
    Command::SetParam {
        addr: ParamAddr {
            track: 0,
            slot: Slot::Host,
            param: i,
        },
        norm: d.to_norm(plain),
        at: Some(0),
    }
}
fn render(e: &mut Engine, n: usize, chunk: usize) -> Vec<f32> {
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    for (a, b) in l.chunks_mut(chunk).zip(r.chunks_mut(chunk)) {
        e.process(a, b);
    }
    assert_eq!(l, r);
    l
}

#[test]
fn note_starts_on_its_exact_sample() {
    for at in [0u64, 1, 63, 64, 100, 777] {
        let (mut e, _) = engine();
        e.push_command(host_param(ENV_ATTACK as u16, 0.001));
        e.push_command(on(1, 0, at));
        let out = render(&mut e, 1000, 1000);
        let first = out.iter().position(|&v| v != 0.0).unwrap();
        assert_eq!(first as u64, at, "note at {at}");
    }
}

#[test]
fn output_is_bit_identical_for_any_callback_size() {
    let run = |chunk: usize| {
        let (mut e, _) = engine();
        e.push_command(on(1, 0, 10));
        e.push_command(on(2, 3, 5_000));
        e.push_command(off(1, 9_000));
        e.push_command(host_param(ENV_RELEASE as u16, 0.3));
        e.push_command(Command::SetParam {
            addr: ParamAddr {
                track: 0,
                slot: Slot::Instrument,
                param: 0,
            },
            norm: 0.2,
            at: Some(7_000),
        });
        render(&mut e, 20_000, chunk)
    };
    let a = run(64);
    assert!(a.iter().any(|&v| v != 0.0));
    for c in [1, 7, 100, 480, 4096, 20_000] {
        assert_eq!(a, run(c), "chunk {c}");
    }
}

#[test]
fn envelope_decays_to_sustain_and_release_frees_the_voice() {
    let (mut e, sh) = engine();
    e.push_command(host_param(ENV_SUSTAIN as u16, 0.5));
    e.push_command(host_param(ENV_RELEASE as u16, 0.1));
    e.push_command(on(1, 0, 0));
    let out = render(&mut e, 48_000, 64);
    let gain = MASTER * 1.0;
    // sustain level: env 0.5 through the master soft clip
    let tail = out[47_000];
    assert!((tail - soft(0.5 * gain)).abs() < 0.01, "{tail}");
    assert_eq!(e.active_voices(), 1);
    e.push_command(off(1, e.pos()));
    let out = render(&mut e, 12_000, 64);
    assert!(out[11_999].abs() < 1e-3);
    assert_eq!(e.active_voices(), 0);
    let snap = sh.snapshot(1, 4);
    assert!(!snap.host.voices[0].active);
}

const MASTER: f32 = 0.352;
fn soft(x: f32) -> f32 {
    oqo_engine::engine::soft_clip(x)
}

#[test]
fn voices_are_limited_and_the_oldest_is_stolen() {
    let (mut e, sh) = engine();
    e.push_command(on(1, 0, 0));
    e.push_command(on(2, 2, 100));
    e.push_command(on(3, 4, 200)); // limit is 2: steals note 1 (oldest, all held)
    render(&mut e, 1000, 64);
    assert_eq!(e.active_voices(), 2);
    let h = sh.snapshot(1, 4).host;
    let pitches: Vec<f32> = h
        .voices
        .iter()
        .filter(|v| v.active)
        .map(|v| v.pitch)
        .collect();
    // C minor from C3: degree 2 = Eb3 (51), degree 4 = G3 (55); degree 0 was stolen
    assert!(
        pitches.contains(&51.0) && pitches.contains(&55.0),
        "{pitches:?}"
    );
    assert!(!pitches.contains(&48.0));
}

#[test]
fn a_released_voice_is_stolen_before_a_held_one() {
    let (mut e, sh) = engine();
    e.push_command(host_param(ENV_RELEASE as u16, 5.0));
    e.push_command(on(1, 0, 0));
    e.push_command(on(2, 2, 10));
    e.push_command(off(2, 500)); // newest note is released, oldest still held
    e.push_command(on(3, 4, 2000));
    render(&mut e, 4000, 64);
    let h = sh.snapshot(1, 4).host;
    let pitches: Vec<f32> = h
        .voices
        .iter()
        .filter(|v| v.active)
        .map(|v| v.pitch)
        .collect();
    assert!(
        pitches.contains(&48.0) && pitches.contains(&55.0),
        "{pitches:?}"
    );
}

#[test]
fn params_are_smoothed_not_stepped() {
    let (mut e, _) = engine();
    e.push_command(host_param(ENV_ATTACK as u16, 0.001));
    e.push_command(host_param(ENV_SUSTAIN as u16, 1.0));
    e.push_command(on(1, 0, 0));
    render(&mut e, 4800, 64);
    e.push_command(Command::SetParam {
        addr: ParamAddr {
            track: 0,
            slot: Slot::Instrument,
            param: 0,
        },
        norm: 0.0, // gain 1 -> 0
        at: Some(e.pos()),
    });
    let out = render(&mut e, 4800, 64);
    assert!(out[0] > 0.5 * out[0].max(0.2), "starts near the old level");
    let mid = out.iter().position(|&v| v < out[0] * 0.5).unwrap();
    assert!(
        (50..1500).contains(&mid),
        "5 ms one-pole, half-way at ~{mid} samples"
    );
    assert!(out[4799] < 1e-3);
}

#[test]
fn scale_and_bend_resolve_pitch_at_the_host() {
    let (mut e, sh) = engine();
    e.push_command(Command::SetScale(Scale::MAJOR));
    e.push_command(on(1, 2, 0)); // E3
    e.push_command(Command::Note {
        track: 0,
        msg: NoteMsg::Bend { semitones: 2.0 },
        at: Some(64),
    });
    render(&mut e, 512, 64);
    let h = sh.snapshot(1, 4).host;
    assert_eq!(h.voices[0].pitch, 54.0); // 52 + 2
    assert_eq!(h.held, 1);
}

#[test]
fn process_and_commands_do_not_allocate() {
    let (mut e, _) = engine();
    let (mut l, mut r) = ([0.0f32; 64], [0.0f32; 64]);
    // commands are built outside; the engine side is what must not allocate
    let cmds = [
        on(1, 0, 10),
        on(2, 3, 100),
        off(1, 3000),
        host_param(2, 0.3),
    ];
    assert_no_alloc::assert_no_alloc(|| {
        for c in cmds {
            e.push_command(c);
        }
        for _ in 0..300 {
            e.process(&mut l, &mut r);
        }
        oqo_engine::enable_ftz();
    });
}

#[test]
fn unsupported_commands_are_counted_not_fatal() {
    let (mut e, _) = engine();
    e.push_command(Command::SetParam {
        addr: ParamAddr {
            track: 3,
            slot: Slot::Instrument,
            param: 0,
        },
        norm: 0.5,
        at: None,
    });
    match e.poll_reply() {
        Some(Reply::Dropped { commands: 1, .. }) => {}
        _ => panic!("expected a Dropped reply"),
    }
    assert!(e.poll_reply().is_none());
}

/// Uses env and a moving param non-linearly, per frame.
struct Nl;
impl Voice for Nl {
    fn start(&mut self, _: &VoiceStart, _: &VoiceCtx) {}
    fn process(&mut self, ctx: &VoiceCtx, out: &mut Stereo, _: &mut Telemetry) -> VoiceStatus {
        for i in 0..ctx.frames {
            let e = ctx.env.at(i, ctx.frames);
            let g = ctx.params.ramp(0).at(i, ctx.frames);
            let y = (e * 40.0 + g * 5.0).sin() + e * e * e;
            out.l[i] += y;
            out.r[i] += y;
        }
        VoiceStatus::Active
    }
    fn reset(&mut self) {}
}

#[test]
fn env_and_param_values_do_not_depend_on_command_splits() {
    let run = |splits: &[u64]| {
        let entry = ModuleEntry {
            create: |_| {
                ModuleInstance::Voiced((0..3).map(|_| Box::new(Nl) as Box<dyn Voice>).collect())
            },
            ..entry()
        };
        let (mut e, _) = Engine::new(SR, 1, &entry).unwrap();
        e.push_command(host_param(ENV_ATTACK as u16, 0.01));
        e.push_command(host_param(ENV_RELEASE as u16, 0.05));
        e.push_command(on(1, 0, 10));
        e.push_command(Command::SetParam {
            addr: ParamAddr {
                track: 0,
                slot: Slot::Instrument,
                param: 0,
            },
            norm: 0.9,
            at: Some(128),
        });
        e.push_command(off(1, 6000));
        for &t in splits {
            e.push_command(Command::Action {
                track: 0,
                slot: Slot::Instrument,
                phase: ActionPhase::Release,
                at: Some(t),
            });
        }
        render(&mut e, 12_000, 64)
    };
    let base = run(&[]);
    assert!(base.iter().any(|&v| v != 0.0));
    let many: Vec<u64> = (1..12_000).step_by(37).collect();
    assert_eq!(base, run(&many), "split every 37 frames changed the output");
    let odd = [3u64, 5, 70, 129, 130, 131, 6001, 6002, 6003, 6500];
    assert_eq!(base, run(&odd));
}
