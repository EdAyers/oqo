//! Headless replay: input log → session → engine → samples, the same code path
//! as live. Sample 0 is the first event's timestamp; each event's commands are
//! stamped `at = round((t - t0) × sr)`, never earlier than the previous one
//! (touch timestamps come from the device clock, keys from arrival).

use crate::Track;
use crate::session::Session;
use oqo_engine::{Engine, Snapshot};
use oqo_io::InputEvent;
use oqo_module::{Command, ModuleEntry, NoteMsg, ParamAddr, Slot};

pub const SAMPLE_RATE: u32 = 48_000;
const TAIL_S: f64 = 0.6;

/// What was sent to the engine (a `Clone` summary of `Command`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sent {
    Note(NoteMsg),
    Param(ParamAddr, f32),
    /// A module handed to a slot (`Command::Swap`) or taken out of it (`Clear`).
    Swap(Slot, &'static str),
    Clear(Slot),
    Other,
}

impl Sent {
    fn of(c: &Command) -> Sent {
        match c {
            Command::Note { msg, .. } => Sent::Note(*msg),
            Command::SetParam { addr, norm, .. } => Sent::Param(*addr, *norm),
            Command::Swap { slot, desc, .. } => Sent::Swap(*slot, desc.id),
            Command::Clear { slot, .. } => Sent::Clear(*slot),
            _ => Sent::Other,
        }
    }
}

#[derive(Clone)]
pub struct Snap {
    pub secs: f64,
    pub session: Session,
    pub snapshot: Snapshot,
}

pub struct Replay {
    pub left: Vec<f32>,
    pub right: Vec<f32>,
    pub sr: u32,
    /// Host time of sample 0.
    pub t0: u64,
    /// `(sample, what)` as fed to the engine.
    pub sent: Vec<(u64, Sent)>,
    pub session: Session,
    pub snaps: Vec<Snap>,
    pub dropped: (u32, u32),
    /// Modules the engine handed back after swaps (it never frees them itself).
    pub retired: usize,
    /// What reached the instrument after the sequencers: `(sample, message)`.
    pub tap: Vec<(u64, NoteMsg)>,
}

pub struct Options {
    /// Callback size used to drive the engine (output must not depend on it).
    pub chunk: usize,
    /// Take a (session, telemetry) snapshot every this many seconds of log time.
    pub snap_every: Option<f64>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            chunk: 256,
            snap_every: None,
        }
    }
}

pub fn run(events: &[InputEvent], entry: &'static ModuleEntry, sr: u32, opt: &Options) -> Replay {
    run_track(events, &Track::new(entry), sr, opt)
}

pub fn run_track(events: &[InputEvent], track: &Track, sr: u32, opt: &Options) -> Replay {
    let (mut engine, shared) = track.engine(sr as f32).expect("engine");
    // every instrument word: a live swap changes the module's param count
    let n_params = oqo_engine::shared::HOST_OFFSET;
    engine.enable_tap(1 << 16);
    let mut session = track.session();
    session.sample_rate = sr as f32;
    let t0 = events.first().map_or(0, |e| e.t().0);
    let (mut left, mut right) = (Vec::new(), Vec::new());
    let mut sent = Vec::new();
    let mut snaps = Vec::new();
    let mut cmds = session.start();
    let (mut dropped, mut retired) = ((0, 0), 0);

    let to_sample = |t: u64| ((t.max(t0) - t0) as f64 * sr as f64 / 1e9).round() as u64;
    let mut last = 0u64;
    let mut next_snap = 0.0;
    let mut out = Vec::new();
    let end_secs = events.last().map_or(0.0, |e| (e.t().0 - t0) as f64 / 1e9);

    // commands that exist before the first event
    for mut c in cmds.drain(..) {
        c.set_at(Some(0));
        sent.push((0, Sent::of(&c)));
        engine.push_command(c);
    }
    let mut snap_at = |engine: &mut Engine,
                       session: &Session,
                       left: &mut Vec<f32>,
                       right: &mut Vec<f32>,
                       secs: f64| {
        render_to(
            engine,
            left,
            right,
            (secs * sr as f64).round() as u64 / 64 * 64,
            opt.chunk,
        );
        snaps.push(Snap {
            secs,
            session: session.clone(),
            snapshot: shared.snapshot(n_params, oqo_engine::host_params::HOST_PARAMS.len()),
        });
    };
    for ev in events {
        let s = to_sample(ev.t().0).max(last);
        last = s;
        if let Some(every) = opt.snap_every {
            while next_snap * sr as f64 <= s as f64 {
                snap_at(&mut engine, &session, &mut left, &mut right, next_snap);
                next_snap += every;
            }
        }
        // The engine renders on a 64-frame grid and may be up to 63 frames ahead of
        // what was asked for, so a command stamped `s` would arrive late. Render only
        // to the last grid boundary at or before `s` (always a block boundary) and the
        // command lands on exactly sample `s`, as it would for a live 64-frame callback.
        render_to(&mut engine, &mut left, &mut right, s / 64 * 64, opt.chunk);
        out.clear();
        session.feed(ev, &mut out);
        for mut c in out.drain(..) {
            c.set_at(Some(s));
            sent.push((s, Sent::of(&c)));
            engine.push_command(c);
        }
        drain(&mut engine, &mut dropped, &mut retired);
    }
    if let Some(every) = opt.snap_every {
        while next_snap <= end_secs + 0.25 {
            snap_at(&mut engine, &session, &mut left, &mut right, next_snap);
            next_snap += every;
        }
    }
    let total = last.max((end_secs * sr as f64).round() as u64) + (TAIL_S * sr as f64) as u64;
    if !events.is_empty() {
        let to = total.max(left.len() as u64);
        render_to(&mut engine, &mut left, &mut right, to, opt.chunk);
    }
    drain(&mut engine, &mut dropped, &mut retired);
    Replay {
        left,
        right,
        sr,
        t0,
        sent,
        session,
        snaps,
        dropped,
        retired,
        tap: engine.tap().to_vec(),
    }
}

/// Takes what the engine hands back (a retired module is simply dropped here: this
/// thread is not the audio thread).
fn drain(engine: &mut Engine, dropped: &mut (u32, u32), retired: &mut usize) {
    while let Some(r) = engine.poll_reply() {
        match r {
            oqo_module::Reply::Dropped { events, commands } => *dropped = (events, commands),
            oqo_module::Reply::Retired(_) => *retired += 1,
            _ => {}
        }
    }
}

fn render_to(
    engine: &mut Engine,
    left: &mut Vec<f32>,
    right: &mut Vec<f32>,
    to: u64,
    chunk: usize,
) {
    // replay stands in for the audio thread, which runs with flush-to-zero (contract §9):
    // without it, denormal counts in the audio would be false alarms
    oqo_engine::enable_ftz();
    let mut done = left.len() as u64;
    while done < to {
        let n = ((to - done) as usize).min(chunk.max(1));
        let (a, b) = (left.len(), right.len());
        left.resize(a + n, 0.0);
        right.resize(b + n, 0.0);
        engine.process(&mut left[a..], &mut right[b..]);
        done += n as u64;
    }
}

/// Sample index of a host time (for asserting where notes land).
pub fn sample_of(t_ns: u64, t0: u64, sr: u32) -> u64 {
    ((t_ns.max(t0) - t0) as f64 * sr as f64 / 1e9).round() as u64
}
