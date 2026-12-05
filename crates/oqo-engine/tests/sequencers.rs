//! Sequencer hosting and the master clock, tested with two tiny sequencers so
//! every effect is attributable to the host: a pass-through/transposer and a
//! metronome that fires on the clock grid.

use oqo_engine::Engine;
use oqo_module::*;

#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const SR: f32 = 48_000.0;

static NO_PAGES: [PageDesc; 0] = [];
static INST: ModuleDesc = ModuleDesc {
    about: "",
    id: "test",
    name: "TEST",
    kind: Kind::Voiced {
        spec: VoiceSpec {
            max_voices: 4,
            default_voices: 4,
            env: EnvPolicy::Host,
        },
        keys: KeyLayout::Isomorphic,
    },
    params: &[],
    pages: &NO_PAGES,
    action: None,
    presets: &[],
    telemetry: &[],
};
struct V(f32);
impl Voice for V {
    fn start(&mut self, _: &VoiceStart, _: &VoiceCtx) {
        self.0 = 0.0;
    }
    fn process(&mut self, ctx: &VoiceCtx, out: &mut Stereo, _: &mut Telemetry) -> VoiceStatus {
        for i in 0..ctx.frames {
            self.0 = (self.0 + ctx.pitch.at(i, ctx.frames) * 0.001).fract();
            out.l[i] += self.0 * 0.2;
            out.r[i] += self.0 * 0.2;
        }
        VoiceStatus::Active
    }
    fn reset(&mut self) {}
}
struct NoView;
impl View for NoView {
    fn draw(&mut self, _: &ViewCtx, _: &mut dyn Canvas) {}
}
fn inst() -> ModuleEntry {
    ModuleEntry {
        desc: &INST,
        create: |_| {
            ModuleInstance::Voiced((0..4).map(|_| Box::new(V(0.0)) as Box<dyn Voice>).collect())
        },
        view: || Box::new(NoView),
    }
}

static SHIFT: ModuleDesc = ModuleDesc {
    about: "",
    id: "shift",
    name: "SHIFT",
    kind: Kind::Sequencer,
    params: &[ParamDesc::stepped("by", "BY", &["0", "2", "4"], 0)],
    pages: &[PageDesc {
        title: "SHIFT",
        params: &[0],
    }],
    action: None,
    presets: &[],
    telemetry: &[],
};
/// Transposes by `BY` degrees (0 = pure pass-through).
struct Shift;
impl Sequencer for Shift {
    fn process(
        &mut self,
        _: &ProcessCtx,
        p: &ParamBlock,
        notes: &[NoteEvent],
        _: &[ActionEvent],
        out: &mut EventSink,
        tel: &mut Telemetry,
    ) {
        let by = 2 * p.index(0) as i16;
        for e in notes {
            let mut e = *e;
            if let NoteMsg::On { degree, .. } = &mut e.msg {
                *degree += by;
            }
            out.push(e);
        }
        tel.words[0] += notes.len() as f32;
    }
    fn reset(&mut self) {}
}
fn shift() -> ModuleEntry {
    ModuleEntry {
        desc: &SHIFT,
        create: |_| ModuleInstance::Sequencer(Box::new(Shift)),
        view: || Box::new(NoView),
    }
}

static METRO: ModuleDesc = ModuleDesc {
    about: "",
    id: "metro",
    name: "METRO",
    kind: Kind::Sequencer,
    params: &[],
    pages: &NO_PAGES,
    action: None,
    presets: &[],
    telemetry: &[],
};
/// One note per beat, off a quarter beat later. Free-running: ignores its input.
#[derive(Default)]
struct Metro {
    n: u64,
    off_at: Option<(NoteId, u64)>,
}
impl Sequencer for Metro {
    fn process(
        &mut self,
        c: &ProcessCtx,
        _: &ParamBlock,
        _: &[NoteEvent],
        _: &[ActionEvent],
        out: &mut EventSink,
        _: &mut Telemetry,
    ) {
        let t = c.transport;
        let end = t.sample_pos + c.frames as u64;
        if let Some((id, at)) = self.off_at
            && at < end
        {
            out.push(NoteEvent {
                offset: at.saturating_sub(t.sample_pos) as u32,
                msg: NoteMsg::Off { id },
            });
            self.off_at = None;
        }
        let mut k = t.beat.ceil();
        loop {
            let f = (t.frame_of_beat(k, c.sample_rate) - 1e-6).ceil();
            if f >= c.frames as f64 {
                break;
            }
            if f >= 0.0 {
                self.n += 1;
                let id = NoteId(1000 + self.n);
                out.push(NoteEvent {
                    offset: f as u32,
                    msg: NoteMsg::On {
                        id,
                        degree: 0,
                        chroma: 0,
                        velocity: 1.0,
                        mods: Mods::default(),
                    },
                });
                let len = 0.25 * t.frames_per_beat(c.sample_rate);
                self.off_at = Some((id, t.sample_pos + f as u64 + len as u64));
            }
            k += 1.0;
        }
    }
    fn reset(&mut self) {}
}
fn metro() -> ModuleEntry {
    ModuleEntry {
        desc: &METRO,
        create: |_| ModuleInstance::Sequencer(Box::<Metro>::default()),
        view: || Box::new(NoView),
    }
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
fn render(e: &mut Engine, n: usize, chunk: usize) -> Vec<f32> {
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    for (a, b) in l.chunks_mut(chunk).zip(r.chunks_mut(chunk)) {
        e.process(a, b);
    }
    l
}
fn engine(seqs: [Option<ModuleEntry>; 2]) -> Engine {
    let (mut e, _) = Engine::new(SR, 7, &inst()).unwrap();
    for (i, s) in seqs.iter().enumerate() {
        if let Some(s) = s {
            e.set_sequencer(i, s, 7).unwrap();
        }
    }
    e.enable_tap(1000);
    e
}
fn on_samples(e: &Engine) -> Vec<u64> {
    e.tap()
        .iter()
        .filter(|(_, m)| matches!(m, NoteMsg::On { .. }))
        .map(|(t, _)| *t)
        .collect()
}

#[test]
fn an_empty_or_neutral_slot_is_a_pass_through() {
    let script = [on(1, 0, 100), on(2, 4, 3000), off(1, 9000), off(2, 12000)];
    let run = |seqs: [Option<ModuleEntry>; 2]| {
        let mut e = engine(seqs);
        for c in &script {
            e.push_command(match c {
                Command::Note { msg, at, .. } => Command::Note {
                    track: 0,
                    msg: *msg,
                    at: *at,
                },
                _ => unreachable!(),
            });
        }
        render(&mut e, 20_000, 256)
    };
    let plain = run([None, None]);
    assert!(plain.iter().any(|&x| x != 0.0));
    assert!(plain == run([Some(shift()), None]), "slot 0 neutral");
    assert!(plain == run([None, Some(shift())]), "slot 1 neutral");
    assert!(plain == run([Some(shift()), Some(shift())]), "both");
}

#[test]
fn slots_chain_in_order_and_notes_keep_their_sample() {
    let mut e = engine([Some(shift()), Some(shift())]);
    // BY index 1 (+2) on slot 0, index 2 (+4) on slot 1: 1 + 2 + 4 = 7
    for (slot, idx) in [(0u8, 1.0), (1, 2.0)] {
        e.push_command(Command::SetParam {
            addr: ParamAddr {
                track: 0,
                slot: Slot::Sequencer(slot),
                param: 0,
            },
            norm: idx / 2.0,
            at: Some(0),
        });
    }
    e.push_command(on(1, 1, 700));
    e.push_command(off(1, 1500));
    render(&mut e, 4000, 100);
    let t = e.tap();
    assert_eq!(t.len(), 2);
    assert_eq!(t[0].0, 700);
    assert!(
        matches!(t[0].1, NoteMsg::On { degree: 7, .. }),
        "{:?}",
        t[0]
    );
    assert_eq!(t[1].0, 1500);
}

#[test]
fn the_clock_fires_exactly_on_the_beat_and_follows_tempo_changes() {
    let mut e = engine([None, Some(metro())]);
    // 120 BPM: a beat is 24000 samples
    render(&mut e, 48_000, 64);
    assert_eq!(on_samples(&e), vec![0, 24_000]);
    // 150 BPM from sample 48000 (beat 2.0): beats land every 19200 samples
    e.push_command(Command::SetTempo { bpm: 150.0 });
    render(&mut e, 57_600, 500);
    assert_eq!(
        on_samples(&e),
        vec![0, 24_000, 48_000, 67_200, 86_400],
        "{:?}",
        e.tap()
    );
    // a tempo that does not divide into whole samples: still never drifts more than a sample
    let mut e = engine([Some(metro()), None]);
    e.push_command(Command::SetTempo { bpm: 97.0 });
    render(&mut e, 480_000, 333);
    let fpb = 60.0 / 97.0 * SR as f64;
    for (k, t) in on_samples(&e).iter().enumerate() {
        let want = (k as f64 * fpb).ceil();
        assert!((*t as f64 - want).abs() <= 1.0, "beat {k}: {t} vs {want}");
    }
    assert!(on_samples(&e).len() >= 16);
}

#[test]
fn sequencer_output_does_not_depend_on_callback_size_or_command_splits() {
    let run = |chunk: usize, splits: bool| {
        let mut e = engine([Some(shift()), Some(metro())]);
        e.push_command(on(1, 2, 5000));
        e.push_command(off(1, 50_000));
        if splits {
            for k in 0..300u64 {
                e.push_command(Command::Action {
                    track: 0,
                    slot: Slot::Instrument,
                    phase: ActionPhase::Release,
                    at: Some(1000 + k * 331),
                });
            }
        }
        let audio = render(&mut e, 100_000, chunk);
        (audio, e.tap().to_vec())
    };
    let a = run(64, false);
    for (chunk, splits) in [(1, false), (333, false), (4096, true), (64, true)] {
        let b = run(chunk, splits);
        assert!(a.1 == b.1, "events differ at chunk {chunk} splits {splits}");
        if let Some(i) = a.0.iter().zip(&b.0).position(|(x, y)| x != y) {
            panic!(
                "audio differs at chunk {chunk} splits {splits}: first at {i}: {} vs {}",
                a.0[i], b.0[i]
            );
        }
    }
    assert!(a.1.len() >= 6);
}

#[test]
fn sequencers_and_the_clock_do_not_allocate() {
    let mut e = engine([Some(shift()), Some(metro())]);
    let (mut l, mut r) = ([0.0f32; 64], [0.0f32; 64]);
    let cmds = [on(1, 0, 10), on(2, 3, 100), off(1, 3000)];
    assert_no_alloc::assert_no_alloc(|| {
        for c in cmds {
            e.push_command(c);
        }
        e.push_command(Command::SetTempo { bpm: 133.0 });
        for _ in 0..2000 {
            e.process(&mut l, &mut r);
        }
    });
}

#[test]
fn song_params_set_tempo_key_and_scale() {
    use oqo_engine::host_params::{HOST_PARAMS, KEY, SCALE, TEMPO};
    let mut e = engine([None, None]);
    let set = |e: &mut Engine, i: usize, plain: f32| {
        e.push_command(Command::SetParam {
            addr: ParamAddr {
                track: 0,
                slot: Slot::Host,
                param: i as u16,
            },
            norm: HOST_PARAMS[i].to_norm(plain),
            at: Some(0),
        })
    };
    set(&mut e, TEMPO, 90.0);
    set(&mut e, KEY, 2.0); // D
    set(&mut e, SCALE, 0.0); // major
    render(&mut e, 64, 64);
    assert_eq!(e.transport().tempo_bpm, 90.0);
    assert_eq!(
        e.scale(),
        Scale {
            base: 50,
            mask: 0b1010_1011_0101
        }
    );
}
