//! Voice modes in the host: poly/mono/legato, note memory, glide, stealing with
//! a fade. A probe voice makes every effect observable: it writes its pitch
//! ramp (per frame) to the output and counts its `start` calls in telemetry.

use oqo_engine::host_params::{
    BEND, ENV_ATTACK, ENV_SUSTAIN, GLIDE, HOST_PARAMS, MODE, MODE_LEGATO, MODE_MONO, VOICES,
};
use oqo_engine::{Engine, Shared};
use oqo_module::*;
use std::sync::Arc;

#[global_allocator]
static A: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

const SR: f32 = 48_000.0;

static PAGES: [PageDesc; 0] = [];
static DESC: ModuleDesc = ModuleDesc {
    about: "",
    id: "probe",
    name: "PROBE",
    kind: Kind::Voiced {
        spec: VoiceSpec {
            max_voices: 4,
            default_voices: 4,
            env: EnvPolicy::Host,
        },
        keys: KeyLayout::Isomorphic,
    },
    params: &[],
    pages: &PAGES,
    action: None,
    presets: &[],
    telemetry: &[],
};

struct Probe {
    starts: f32,
}
impl Voice for Probe {
    fn start(&mut self, _: &VoiceStart, _: &VoiceCtx) {
        self.starts += 1.0;
    }
    fn process(&mut self, ctx: &VoiceCtx, out: &mut Stereo, tel: &mut Telemetry) -> VoiceStatus {
        for i in 0..ctx.frames {
            let y = ctx.pitch.at(i, ctx.frames) * 0.01;
            out.l[i] += y;
            out.r[i] += y;
        }
        tel.words[8 + ctx.index] = self.starts;
        VoiceStatus::Active
    }
    fn reset(&mut self) {}
}
struct NoView;
impl View for NoView {
    fn draw(&mut self, _: &ViewCtx, _: &mut dyn Canvas) {}
}

fn engine() -> (Engine, Arc<Shared>) {
    let entry = ModuleEntry {
        desc: &DESC,
        create: |_| {
            ModuleInstance::Voiced(
                (0..4)
                    .map(|_| Box::new(Probe { starts: 0.0 }) as Box<dyn Voice>)
                    .collect(),
            )
        },
        view: || Box::new(NoView),
    };
    let (mut e, sh) = Engine::new(SR, 1, &entry).unwrap();
    // flat envelope: nothing but the pitch and the voice handling moves
    e.push_command(host(ENV_ATTACK, 0.001, 0));
    e.push_command(host(ENV_SUSTAIN, 1.0, 0));
    (e, sh)
}

fn host(i: usize, plain: f32, at: u64) -> Command {
    Command::SetParam {
        addr: ParamAddr {
            track: 0,
            slot: Slot::Host,
            param: i as u16,
        },
        norm: HOST_PARAMS[i].to_norm(plain),
        at: Some(at),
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
fn run(e: &mut Engine, n: usize) -> Vec<f32> {
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    for (a, b) in l.chunks_mut(64).zip(r.chunks_mut(64)) {
        e.process(a, b);
    }
    l
}
/// (pitch, starts, stage) of every active voice.
fn voices(sh: &Shared) -> Vec<(f32, f32, u8)> {
    let h = sh.snapshot(0, 8).host;
    let m = sh.snapshot(0, 8).module;
    (0..4)
        .filter(|&i| h.voices[i].active)
        .map(|i| (h.voices[i].pitch, m.words[8 + i], h.voices[i].stage))
        .collect()
}
// C natural minor from C3: degrees 0, 2, 4, 7 = 48, 51, 55, 60

#[test]
fn mono_follows_the_last_note_and_remembers_held_ones() {
    let (mut e, sh) = engine();
    e.push_command(host(MODE, MODE_MONO as f32, 0));
    e.push_command(on(1, 0, 100));
    e.push_command(on(2, 2, 3000));
    e.push_command(on(3, 4, 6000));
    e.push_command(off(3, 9000)); // top released: back to note 2
    e.push_command(off(1, 12000)); // buried note released: nothing changes
    e.push_command(off(2, 15000)); // last held note released: voice releases
    let mut seen = Vec::new();
    for t in [2000, 5000, 8000, 11000, 14000] {
        let n = t - e.pos() as usize;
        run(&mut e, n);
        let v = voices(&sh);
        assert_eq!(v.len(), 1, "one voice at {t}: {v:?}");
        seen.push((v[0].0, v[0].2));
    }
    let pitches: Vec<f32> = seen.iter().map(|s| s.0).collect();
    assert_eq!(pitches, vec![48.0, 51.0, 55.0, 51.0, 51.0]);
    let n = 15_100 - e.pos() as usize;
    run(&mut e, n);
    assert_eq!(voices(&sh)[0].2, 2, "released after the last key went up");
    run(&mut e, 48_000);
    assert_eq!(e.active_voices(), 0);
}

#[test]
fn mono_retriggers_every_note_legato_never_while_a_key_is_held() {
    for (mode, label) in [(MODE_MONO, "mono"), (MODE_LEGATO, "legato")] {
        let (mut e, sh) = engine();
        e.push_command(host(MODE, mode as f32, 0));
        e.push_command(on(1, 0, 100));
        e.push_command(on(2, 2, 3000)); // overlaps note 1
        e.push_command(off(2, 6000)); // returns to note 1
        e.push_command(off(1, 9000));
        e.push_command(on(3, 4, 30_000)); // after the release: always a new attack
        let mut starts = Vec::new();
        for t in [2000, 5000, 8000, 20_000, 40_000] {
            let n = t - e.pos() as usize;
            run(&mut e, n);
            let v = voices(&sh);
            // note 1 released at 9000 with a 0.25 s release: gone by 20 000? no, still ringing
            starts.push(v.last().map_or(0.0, |x| x.1));
            if t == 5000 {
                assert_eq!(v[0].0, 51.0, "{label}");
            }
        }
        match mode {
            // 1 (n1), 2 (n2), 3 (n2 off -> back to n1), n1 released, then n3
            MODE_MONO => assert_eq!(starts, vec![1.0, 2.0, 3.0, 3.0, 4.0], "{label}"),
            // one start for the first note, none while a key is held
            _ => assert_eq!(starts[..3], [1.0, 1.0, 1.0], "{label}"),
        }
        if mode == MODE_LEGATO {
            assert_eq!(starts[4], 2.0, "legato: a note after silence retriggers");
            // the envelope kept running through the overlap: never back in attack
        }
    }
}

#[test]
fn glide_reaches_the_target_exactly_at_the_set_time() {
    let (mut e, sh) = engine();
    e.push_command(host(MODE, MODE_LEGATO as f32, 0));
    e.push_command(host(GLIDE, 0.1, 0));
    e.push_command(on(1, 0, 0)); // 48
    e.push_command(on(2, 7, 10_048)); // 60: 12 semitones over 4800 frames
    run(&mut e, 10_048);
    assert_eq!(voices(&sh)[0].0, 48.0);
    run(&mut e, 2400 / 64 * 64); // 2368 frames in
    let mid = voices(&sh)[0].0;
    let want = 48.0 + 12.0 * 2368.0 / 4800.0;
    assert!((mid - want).abs() < 1e-3, "{mid} vs {want}");
    run(&mut e, 2432 - 2368); // 2432 frames in: 4800 frames after the note is 4800 - ...
    let pos = e.pos() - 10_048;
    assert!(pos < 4800 && voices(&sh)[0].0 < 60.0);
    run(&mut e, 4800 - 2432 - 64);
    assert!(voices(&sh)[0].0 < 60.0, "one block early");
    run(&mut e, 64);
    assert_eq!(voices(&sh)[0].0, 60.0, "exactly on time");
}

#[test]
fn glide_does_not_depend_on_where_blocks_are_split() {
    let play = |splits: &[u64]| {
        let (mut e, _) = engine();
        e.push_command(host(MODE, MODE_LEGATO as f32, 0));
        e.push_command(host(GLIDE, 0.05, 0));
        e.push_command(on(1, 0, 100));
        e.push_command(on(2, 5, 3000));
        e.push_command(off(2, 9000));
        e.push_command(off(1, 9100));
        for &t in splits {
            // a param command re-stating its value: only cuts the sub-block
            e.push_command(host(GLIDE, 0.05, t));
        }
        run(&mut e, 12_000)
    };
    let base = play(&[]);
    let cut = play(&(1..12_000).step_by(37).collect::<Vec<_>>());
    let worst = base
        .iter()
        .zip(&cut)
        .map(|(a, b)| (a - b).abs())
        .fold(0.0f32, f32::max);
    assert!(base.iter().any(|v| v.abs() > 0.1));
    assert!(worst < 1e-5, "{worst}");
}

#[test]
fn poly_glide_starts_each_note_at_the_previous_one() {
    let (mut e, sh) = engine();
    e.push_command(host(GLIDE, 0.1, 0));
    e.push_command(on(1, 0, 0));
    e.push_command(on(2, 7, 4096)); // a second voice, gliding up from 48
    run(&mut e, 4096 + 64);
    let v = voices(&sh);
    assert_eq!(v.len(), 2);
    let new = v.iter().find(|x| x.0 != 48.0).unwrap().0;
    assert!(new > 48.0 && new < 49.0, "{new}");
    run(&mut e, 6000);
    assert!(voices(&sh).iter().any(|x| x.0 == 60.0));
}

#[test]
fn a_stolen_voice_fades_out_before_the_new_note_starts() {
    let (mut e, sh) = engine();
    e.push_command(host(VOICES, 0.0, 0)); // one voice
    e.push_command(on(1, 7, 0));
    e.push_command(on(2, 7, 6400)); // same pitch: any dip is the fade
    let out = run(&mut e, 12_000);
    let steady = out[6000];
    assert!(steady > 0.1);
    // down to silence within ~3 ms, then up again, in small steps
    let dip = out[6400..6700].iter().copied().fold(f32::MAX, f32::min);
    assert!(dip < steady * 0.02, "fades to zero: {dip} vs {steady}");
    let worst = out[6300..7000]
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    assert!(
        worst < steady * 0.05,
        "steps stay small: {worst} vs {steady}"
    );
    assert!((out[8000] - steady).abs() < steady * 0.01, "back to full");
    assert_eq!(voices(&sh)[0].1, 2.0, "restarted once the fade was over");
    // hard cut for comparison: the old behaviour restarts at once
    let (mut e, _) = engine();
    e.set_steal_fade_ms(0.0);
    e.push_command(host(VOICES, 0.0, 0));
    e.push_command(on(1, 7, 0));
    e.push_command(on(2, 7, 6400));
    let hard = run(&mut e, 7000);
    assert!(hard[6400..6700].iter().all(|v| *v > steady * 0.9), "no dip");
}

#[test]
fn a_note_released_before_its_voice_finished_fading_still_ends() {
    let (mut e, sh) = engine();
    e.push_command(host(VOICES, 0.0, 0));
    e.push_command(on(1, 0, 0));
    e.push_command(on(2, 4, 3000));
    e.push_command(off(2, 3050)); // before the 144-frame fade is over
    run(&mut e, 4000);
    assert_eq!(voices(&sh).len(), 1);
    assert_eq!(voices(&sh)[0].2, 2, "starts, then releases");
    run(&mut e, 48_000);
    assert_eq!(e.active_voices(), 0, "no hanging voice");
}

#[test]
fn voice_count_limits_polyphony_and_all_modes_free_their_voices() {
    for count in [1.0, 2.0, 3.0, 4.0] {
        let (mut e, _) = engine();
        e.push_command(host(VOICES, count - 1.0, 0)); // choice index = count - 1
        for k in 0..6u64 {
            e.push_command(on(1 + k, k as i16, 100 + 50 * k));
            e.push_command(off(1 + k, 20_000 + 10 * k));
        }
        run(&mut e, 4000);
        assert_eq!(e.active_voices(), (count as usize).min(4));
        run(&mut e, 100_000);
        assert_eq!(e.active_voices(), 0);
    }
}

#[test]
fn bend_is_clamped_to_its_range() {
    let (mut e, sh) = engine();
    e.push_command(host(BEND, 2.0, 0));
    e.push_command(on(1, 0, 0));
    e.push_command(Command::Note {
        track: 0,
        msg: NoteMsg::Bend { semitones: 7.0 },
        at: Some(1000),
    });
    run(&mut e, 4000);
    assert_eq!(voices(&sh)[0].0, 50.0);
}

#[test]
fn modes_do_not_allocate() {
    let (mut e, _) = engine();
    let cmds = [
        host(MODE, MODE_LEGATO as f32, 0),
        host(GLIDE, 0.05, 0),
        on(1, 0, 10),
        on(2, 3, 600),
        on(3, 5, 900),
        off(2, 3000),
        host(MODE, MODE_MONO as f32, 4000),
        on(4, 1, 4100),
        off(4, 5000),
    ];
    assert_no_alloc::assert_no_alloc(|| {
        for c in cmds {
            e.push_command(c);
        }
        let (mut l, mut r) = ([0.0f32; 64], [0.0f32; 64]);
        for _ in 0..400 {
            e.process(&mut l, &mut r);
        }
    });
}
