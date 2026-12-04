//! Drives the real host (`oqo_engine::Engine`) offline with a script of timed
//! events: the same code path the app uses, so what the harness hears is what
//! the app plays.

use oqo_engine::{Engine, Shared};
use oqo_module::*;
use std::sync::Arc;

pub const SR: f32 = 48_000.0;

#[derive(Clone, Copy, Debug)]
pub enum Ev {
    /// Instrument param `index`, NORMALISED value.
    Param(usize, f32),
    /// Host param (`oqo_engine::host_params`) `index`, PLAIN value (stepped: the choice index).
    Host(usize, f32),
    On(u64, i16),
    Off(u64),
    /// A no-op that makes the host end its sub-block at this frame, to move
    /// where `process` calls are split (chunk-independence check).
    Split,
}

#[derive(Clone, Debug, Default)]
pub struct Script {
    pub evs: Vec<(u64, Ev)>,
    /// Frames to render.
    pub len: usize,
}

impl Script {
    pub fn new(secs: f32) -> Self {
        Self {
            evs: Vec::new(),
            len: (secs * SR) as usize,
        }
    }
    pub fn at(mut self, t: f32, ev: Ev) -> Self {
        self.evs.push(((t * SR) as u64, ev));
        self
    }
    pub fn at_frame(mut self, t: u64, ev: Ev) -> Self {
        self.evs.push((t, ev));
        self
    }
}

pub struct Played {
    pub l: Vec<f32>,
    pub r: Vec<f32>,
    pub engine: Engine,
    pub shared: Arc<Shared>,
}

pub fn command(ev: Ev, at: u64) -> Command {
    match ev {
        Ev::Param(i, norm) => Command::SetParam {
            addr: ParamAddr {
                track: 0,
                slot: Slot::Instrument,
                param: i as u16,
            },
            norm,
            at: Some(at),
        },
        Ev::Host(i, plain) => Command::SetParam {
            addr: ParamAddr {
                track: 0,
                slot: Slot::Host,
                param: i as u16,
            },
            norm: oqo_engine::host_params::HOST_PARAMS[i].to_norm(plain),
            at: Some(at),
        },
        Ev::On(id, degree) => Command::Note {
            track: 0,
            msg: NoteMsg::On {
                id: NoteId(id),
                degree,
                chroma: 0,
                velocity: 1.0,
                mods: Mods::default(),
            },
            at: Some(at),
        },
        Ev::Off(id) => Command::Note {
            track: 0,
            msg: NoteMsg::Off { id: NoteId(id) },
            at: Some(at),
        },
        Ev::Split => Command::Action {
            track: 0,
            slot: Slot::Instrument,
            phase: ActionPhase::Release,
            at: Some(at),
        },
    }
}

pub fn new_engine(entry: &ModuleEntry) -> Result<(Engine, Arc<Shared>), String> {
    Engine::new(SR, 1, entry)
}

/// Queues every event of `script` (all up front: the engine is still at sample 0,
/// so every command lands on its exact sample).
pub fn queue(engine: &mut Engine, script: &Script) {
    for &(at, ev) in &script.evs {
        engine.push_command(command(ev, at));
    }
}

/// Renders `n` frames in callbacks of `chunk` frames.
pub fn render(engine: &mut Engine, n: usize, chunk: usize) -> (Vec<f32>, Vec<f32>) {
    let (mut l, mut r) = (vec![0.0; n], vec![0.0; n]);
    for (a, b) in l.chunks_mut(chunk.max(1)).zip(r.chunks_mut(chunk.max(1))) {
        engine.process(a, b);
    }
    (l, r)
}

pub fn play(entry: &ModuleEntry, script: &Script, chunk: usize) -> Result<Played, String> {
    let (mut engine, shared) = new_engine(entry)?;
    queue(&mut engine, script);
    let (l, r) = render(&mut engine, script.len, chunk);
    Ok(Played {
        l,
        r,
        engine,
        shared,
    })
}

/// Voices the module can play at once (default count).
pub fn voices(desc: &ModuleDesc) -> usize {
    match desc.kind {
        Kind::Voiced { spec, .. } => spec.default_voices as usize,
        _ => 1,
    }
}

/// The reference script: one note, a chord, then more notes than voices
/// (forces stealing), then silence for the releases. `norms` sets every param
/// at frame 0 (empty = defaults).
pub fn standard(desc: &ModuleDesc, norm: Option<f32>) -> Script {
    let mut s = Script::new(6.0);
    if let Some(n) = norm {
        for i in 0..desc.params.len() {
            s = s.at_frame(0, Ev::Param(i, n));
        }
    }
    s = s.at(0.1, Ev::On(1, 3)).at(0.9, Ev::Off(1));
    for (k, d) in [0i16, 2, 4, 7].into_iter().enumerate() {
        s = s
            .at(1.5 + 0.001 * k as f32, Ev::On(2 + k as u64, d))
            .at(2.1, Ev::Off(2 + k as u64));
    }
    let n = voices(desc) as u64 + 1;
    for k in 0..n {
        s = s
            .at(3.0 + 0.01 * k as f32, Ev::On(10 + k, (k as i16) * 2))
            .at(3.6, Ev::Off(10 + k));
    }
    s
}
