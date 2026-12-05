//! Each sequencer check must bite: a deliberately broken sequencer per check, and
//! the message must name the problem. `GOOD` (a transposer) is the control: it
//! passes everything.

use oqo_harness::{Check, Options, Status, run, seq};
use oqo_module::*;
use std::sync::atomic::{AtomicU64, Ordering};

#[global_allocator]
static A: oqo_harness::alloc::CountingAlloc = oqo_harness::alloc::CountingAlloc;

const GOOD: u8 = 0;
const STUCK: u8 = 1; // forgets the Offs
const STRAY_OFF: u8 = 2; // an Off for a note it never started
const OFF_GRID: u8 = 3; // free-running at a fixed sample period instead of the clock
const SPLIT_DEPENDENT: u8 = 4; // counts process() calls
const ALLOC: u8 = 5;
const NONDET: u8 = 6; // a global counter
const DEAD_PARAM: u8 = 7;
const FLOOD: u8 = 8; // 70 notes per key: more than the sink holds
const VIEW_PANIC: u8 = 9;
const VIEW_BLANK: u8 = 10;
const NEVER_STOPS: u8 = 11; // keeps playing after every key is up

static PARAMS: [ParamDesc; 1] = [ParamDesc::stepped("by", "BY", &["0", "2", "4"], 1)];
static PAGES: [PageDesc; 1] = [PageDesc {
    title: "MAIN",
    params: &[0],
}];
static DESC: ModuleDesc = ModuleDesc {
    about: "",
    id: "broken-seq",
    name: "TEST",
    kind: Kind::Sequencer,
    params: &PARAMS,
    pages: &PAGES,
    action: None,
    presets: &[],
    telemetry: &["notes"],
};

static INSTANCES: AtomicU64 = AtomicU64::new(0);

struct S<const F: u8> {
    calls: u64,
    sample: u64,
    held: u32,
    n: u64,
    shift: i16,
    off_at: Option<(NoteId, u64)>,
}

impl<const F: u8> S<F> {
    fn new() -> Self {
        S {
            calls: 0,
            sample: 0,
            held: 0,
            n: 0,
            shift: if F == NONDET {
                INSTANCES.fetch_add(1, Ordering::Relaxed) as i16
            } else {
                0
            },
            off_at: None,
        }
    }
}

fn on(offset: u32, id: u64, degree: i16) -> NoteEvent {
    NoteEvent {
        offset,
        msg: NoteMsg::On {
            id: NoteId(id),
            degree,
            chroma: 0,
            velocity: 1.0,
            mods: Mods::default(),
        },
    }
}

impl<const F: u8> Sequencer for S<F> {
    fn process(
        &mut self,
        ctx: &ProcessCtx,
        p: &ParamBlock,
        notes: &[NoteEvent],
        _: &[ActionEvent],
        out: &mut EventSink,
        tel: &mut Telemetry,
    ) {
        self.calls += 1;
        let pos = ctx.transport.sample_pos;
        let by = if F == DEAD_PARAM {
            2
        } else {
            2 * p.index(0) as i16
        };
        for e in notes {
            let mut e = *e;
            match &mut e.msg {
                NoteMsg::On { degree, .. } => {
                    self.held += 1;
                    *degree += by + self.shift;
                    if F == FLOOD {
                        for k in 0..70u8 {
                            if let NoteMsg::On { id, .. } = e.msg {
                                let mut c = e;
                                c.msg = on(0, id.child(k % 16).0 + k as u64 * 77, 0).msg;
                                out.push(c);
                            }
                        }
                        continue;
                    }
                }
                NoteMsg::Off { id } => {
                    let id = *id;
                    self.held = self.held.saturating_sub(1);
                    if F == STUCK {
                        continue;
                    }
                    if F == STRAY_OFF {
                        out.push(e);
                        out.push(NoteEvent {
                            offset: e.offset,
                            msg: NoteMsg::Off {
                                id: NoteId(id.0 + 1000),
                            },
                        });
                        continue;
                    }
                }
                _ => {}
            }
            out.push(e);
        }
        tel.words[0] += notes.len() as f32;
        let end = pos + ctx.frames as u64;
        if let Some((id, at)) = self.off_at
            && at < end
        {
            out.push(NoteEvent {
                offset: at.saturating_sub(pos) as u32,
                msg: NoteMsg::Off { id },
            });
            self.off_at = None;
        }
        match F {
            OFF_GRID if self.held > 0 => {
                // every 7919 samples, whatever the tempo
                while self.sample < end {
                    if self.sample >= pos {
                        self.n += 1;
                        let id = (1 << 40) + self.n;
                        out.push(on((self.sample - pos) as u32, id, 0));
                        self.off_at = Some((NoteId(id), self.sample + 100));
                    }
                    self.sample += 7919;
                }
            }
            SPLIT_DEPENDENT if self.calls.is_multiple_of(50) && self.off_at.is_none() => {
                self.n += 1;
                let id = (1 << 40) + self.n;
                out.push(on(0, id, 0));
                self.off_at = Some((NoteId(id), pos + 64));
            }
            NEVER_STOPS => {
                // an arp-like generator with no gate on the held count
                let f = ctx.transport.beat.ceil();
                let at = ctx.transport.frame_of_beat(f, ctx.sample_rate).ceil();
                if at >= 0.0 && (at as usize) < ctx.frames && self.off_at.is_none() {
                    self.n += 1;
                    let id = (1 << 40) + self.n;
                    out.push(on(at as u32, id, 0));
                    self.off_at = Some((NoteId(id), pos + at as u64 + 100));
                }
            }
            ALLOC if self.calls.is_multiple_of(10) => {
                let mut v: Vec<u8> = Vec::with_capacity(8);
                v.push(1);
                std::hint::black_box(&v);
            }
            _ => {}
        }
    }
    fn reset(&mut self) {}
}

struct V<const F: u8>;
impl<const F: u8> View for V<F> {
    fn draw(&mut self, ctx: &ViewCtx, c: &mut dyn Canvas) {
        let (w, h) = c.size();
        if F == VIEW_BLANK {
            return;
        }
        if F == VIEW_PANIC && w < 8 {
            let v: Vec<u8> = Vec::new();
            let _ = std::hint::black_box(v[w]);
        }
        if w < 8 || h < 2 {
            return;
        }
        c.text(0, 0, &format!("notes {}", ctx.telemetry.words[0]), 0.7);
        for i in 0..ctx.telemetry.words[0].min(30.0) as i32 {
            c.dot(i * 2, 10, 0.8);
        }
    }
}

const fn entry<const F: u8>() -> ModuleEntry {
    ModuleEntry {
        desc: &DESC,
        create: |_| ModuleInstance::Sequencer(Box::new(S::<F>::new())),
        view: || Box::new(V::<F>),
    }
}

static E_GOOD: ModuleEntry = entry::<GOOD>();
static E_STUCK: ModuleEntry = entry::<STUCK>();
static E_STRAY: ModuleEntry = entry::<STRAY_OFF>();
static E_OFFGRID: ModuleEntry = entry::<OFF_GRID>();
static E_SPLIT: ModuleEntry = entry::<SPLIT_DEPENDENT>();
static E_ALLOC: ModuleEntry = entry::<ALLOC>();
static E_NONDET: ModuleEntry = entry::<NONDET>();
static E_DEAD: ModuleEntry = entry::<DEAD_PARAM>();
static E_FLOOD: ModuleEntry = entry::<FLOOD>();
static E_VPANIC: ModuleEntry = entry::<VIEW_PANIC>();
static E_VBLANK: ModuleEntry = entry::<VIEW_BLANK>();
static E_NEVER: ModuleEntry = entry::<NEVER_STOPS>();

fn fails(c: Check, words: &[&str]) {
    assert_eq!(c.status, Status::Fail, "expected a failure: {c:?}");
    let text = format!("{} {}", c.summary, c.fix).to_lowercase();
    for w in words {
        assert!(text.contains(w), "message lacks {w:?}: {c:?}");
    }
}

#[test]
fn the_good_sequencer_passes_every_check() {
    let rep = run(&E_GOOD, &Options { out_dir: None });
    println!("{}", rep.render());
    assert!(rep.failures().is_empty(), "{}", rep.render());
    assert!(
        rep.checks.iter().all(|c| c.status == Status::Pass),
        "{}",
        rep.render()
    );
    for name in [
        "balanced",
        "grid",
        "params",
        "chunks",
        "determinism",
        "realtime",
        "cpu",
        "view",
    ] {
        assert!(rep.check(name).is_some(), "no {name} check");
    }
}

#[test]
fn balanced_bites_on_stuck_stray_flooding_and_runaway_notes() {
    fails(seq::balanced(&E_STUCK), &["stuck note", "never ended"]);
    fails(seq::balanced(&E_STRAY), &["never started"]);
    fails(seq::balanced(&E_FLOOD), &["dropped", "sink"]);
    fails(seq::balanced(&E_NEVER), &["still starting notes"]);
}

#[test]
fn grid_bites_on_a_free_running_generator_that_ignores_the_clock() {
    fails(seq::grid(&E_OFFGRID), &["grid point", "transport"]);
    // the real clock-driven one passes (and the control, which only transposes)
    assert_eq!(seq::grid(&E_GOOD).status, Status::Pass);
    assert_eq!(seq::grid(&oqo_mod_arp::ENTRY).status, Status::Pass);
}

#[test]
fn chunks_bites_when_output_depends_on_how_the_host_splits_blocks() {
    fails(seq::chunks(&E_SPLIT), &["split", "ctx.frames"]);
}

#[test]
fn realtime_bites_on_allocation() {
    fails(seq::realtime(&E_ALLOC), &["allocation", "audio thread"]);
}

#[test]
fn determinism_bites_on_global_state() {
    fails(seq::determinism(&E_NONDET), &["same seed", "static"]);
}

#[test]
fn params_bites_on_a_dead_param() {
    fails(seq::params(&E_DEAD), &["by", "changes no note"]);
}

#[test]
fn view_bites_on_a_panic_and_a_blank_stage() {
    fails(seq::view(&E_VPANIC, None).0, &["panicked", "3x1"]);
    let c = seq::view(&E_VBLANK, None).0;
    fails(c, &["empty"]);
}

#[test]
fn the_registered_sequencers_pass() {
    for e in [&oqo_mod_chord::ENTRY, &oqo_mod_arp::ENTRY] {
        let rep = run(e, &Options { out_dir: None });
        assert!(rep.failures().is_empty(), "{}", rep.render());
    }
}
