//! Headless replay: input log → session → engine → samples, plus the session
//! state at chosen times for rendering PNG frames.

use crate::engine::Engine;
use crate::session::{AudioMsg, Session};
use oqo_io::InputEvent;

pub const SAMPLE_RATE: u32 = 48_000;
const TAIL_S: f64 = 0.6;

pub struct Replay {
    pub samples: Vec<f32>,
    pub sr: u32,
    /// Host time of sample 0.
    pub t0: u64,
    /// `(sample index, msg)` as fed to the engine (the audio the log asked for).
    pub msgs: Vec<(u64, AudioMsg)>,
    /// Final session state.
    pub session: Session,
}

/// Run `events` through a fresh session. Sample 0 is the first event's time;
/// each message lands on `round((t - t0) * sr)`, never earlier than the one
/// before it (touch timestamps come from the device clock, keys from arrival).
pub fn run(events: &[InputEvent], sr: u32, pressure_scale: f32, block: usize) -> Replay {
    run_with(events, sr, pressure_scale, block, |_, _| {})
}

/// Like [`run`], calling `observe(t_ns, &session)` after each event is fed.
pub fn run_with(
    events: &[InputEvent],
    sr: u32,
    pressure_scale: f32,
    block: usize,
    mut observe: impl FnMut(u64, &Session),
) -> Replay {
    let mut session = Session::new(pressure_scale);
    let t0 = events.first().map_or(0, |e| e.t().0);
    let mut msgs = Vec::new();
    let mut last = 0u64;
    let mut out = Vec::new();
    for ev in events {
        out.clear();
        session.feed(ev, &mut out);
        let s = (((ev.t().0.max(t0)) - t0) as f64 * sr as f64 / 1e9).round() as u64;
        last = last.max(s);
        for m in &out {
            msgs.push((last, *m));
        }
        observe(ev.t().0, &session);
    }
    let total = last + (TAIL_S * sr as f64) as u64;
    let mut engine = Engine::new(sr);
    let mut samples = vec![0.0f32; if events.is_empty() { 0 } else { total as usize }];
    let mut next = 0;
    for chunk in samples.chunks_mut(block.max(1)) {
        let end = engine.pos + chunk.len() as u64;
        while next < msgs.len() && msgs[next].0 < end {
            engine.push(msgs[next].0, msgs[next].1);
            next += 1;
        }
        engine.render(chunk);
    }
    Replay {
        samples,
        sr,
        t0,
        msgs,
        session,
    }
}

pub fn sample_of(t_ns: u64, t0: u64, sr: u32) -> u64 {
    ((t_ns.max(t0) - t0) as f64 * sr as f64 / 1e9).round() as u64
}
