//! The engine: pending-command queue, sample-accurate sub-block splitting,
//! voice allocation, host envelope, master stage, telemetry.
//!
//! Rendering runs on a global grid of 64-frame sub-blocks (split further at
//! every command time). The callback buffer size is therefore irrelevant: the
//! output is bit-identical whether the caller asks for 1, 64 or 4096 frames at
//! a time. Real-time rules: nothing in `process`/`push_command` allocates
//! (except dropping an unsupported `Swap`, which the live app never sends).

use crate::host_params::{
    BEND, BEND_RANGES, ENV_ATTACK, ENV_DECAY, ENV_RELEASE, ENV_SUSTAIN, GLIDE, HOST_PARAMS, KEY,
    MODE, MODE_LEGATO, MODE_POLY, MODS, SCALE, TEMPO, VOICES, defaults_norm, mod_depth, mod_target,
    song_scale,
};
use crate::params::ParamSet;
use crate::shared::{HOST_OFFSET, PARAM_CELL, SEQ_CELL, Shared};
use crate::targets::{Modules, targets};
use oqo_module::{
    ActionEvent, ActionPhase, Command, EnvBlock, EnvPolicy, EventSink, HostTelemetry, InitCtx,
    Kind, MAX_BLOCK, MAX_TEL_VOICES, Modulator, ModuleDesc, ModuleEntry, ModuleInstance, NoteEvent,
    NoteId, NoteMsg, ProcessCtx, Ramp, Reply, Scale, Sequencer, Slot, Stereo, Telemetry, Transport,
    Voice, VoiceCtx, VoiceStart, VoiceStatus, VoiceTel,
};
use std::sync::Arc;

const PENDING: usize = 1024;
/// Master gain before the soft clip (the gesture lab's `GAIN * 2.2`).
const MASTER_GAIN: f32 = 0.352;
/// A host-env voice in release is freed once its envelope falls below this.
const ENV_FLOOR: f32 = 1e-4;
/// A stolen (or retriggered) voice fades out over this long before the new note
/// starts on it: a hard restart would click.
pub const STEAL_FADE_MS: f32 = 3.0;
/// Below this envelope a voice is restarted at once: nothing to fade.
const STEAL_MIN_ENV: f32 = 1e-3;
/// Mono/legato note memory (held keys, last one wins).
const STACK: usize = 16;
/// Events one sequencer stage can emit per sub-block (more are dropped and counted).
const CHAIN: usize = 64;
/// Sequencer slots per track (contract: two fixed slots, "shape" then "play").
pub const SEQ_SLOTS: usize = 2;
/// Action events queued per sequencer slot per sub-block.
const ACTIONS: usize = 4;
const NO_EVENT: NoteEvent = NoteEvent {
    offset: 0,
    msg: NoteMsg::Bend { semitones: 0.0 },
};
const NO_ACTION: ActionEvent = ActionEvent {
    offset: 0,
    phase: ActionPhase::Release,
};

/// Set flush-to-zero / denormals-are-zero on the calling thread (contract §9:
/// the host does it on the audio thread). No-op on other architectures.
pub fn enable_ftz() {
    #[cfg(target_arch = "aarch64")]
    // SAFETY: reads and writes the thread's own FPCR register; setting the FZ
    // bit (24) only changes how subnormal floats are handled.
    unsafe {
        std::arch::asm!(
            "mrs {r}, fpcr",
            "orr {r}, {r}, #(1 << 24)",
            "msr fpcr, {r}",
            r = out(reg) _,
            options(nomem, nostack)
        );
    }
    #[cfg(target_arch = "x86_64")]
    // SAFETY: sets FTZ (bit 15) and DAZ (bit 6) in this thread's MXCSR.
    unsafe {
        #[allow(deprecated)]
        {
            let m = std::arch::x86_64::_mm_getcsr();
            std::arch::x86_64::_mm_setcsr(m | 0x8040);
        }
    }
}

/// `Command`s are not `Copy` (`Swap` owns a module); the queue holds the
/// `Copy` subset the engine understands.
#[derive(Clone, Copy, Debug)]
enum Ev {
    SetParam { slot: Slot, param: u16, norm: f32 },
    Note(NoteMsg),
    Action { slot: Slot, phase: ActionPhase },
    Scale(Scale),
    Tempo(f32),
}

#[derive(Clone, Copy)]
struct Sched {
    at: u64,
    ev: Ev,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Stage {
    Attack,
    Decay,
    Release,
    /// Fading out (`fade_left` frames to go) so that `pending` can start on this voice.
    Steal,
}

/// A note waiting for its voice to finish fading out.
#[derive(Clone, Copy, Debug)]
struct Note {
    id: NoteId,
    degree: i16,
    /// Scale-resolved pitch (fractional MIDI), without bend.
    pitch: f32,
    velocity: f32,
    /// Glide origin; `None` = the voice's own pitch if it is sounding, else the previous note's.
    from: Option<f32>,
    /// False when the note-off already arrived (a very short note).
    gate: bool,
}

#[derive(Clone, Copy)]
struct Slot_ {
    active: bool,
    id: NoteId,
    age: u64,
    stage: Stage,
    env: f32,
    gate: bool,
    /// Glide line in note space (no bend): `g_from` at sample `g_t0`, `g_to`
    /// from `g_t0 + g_len` on. Linear in semitones, so any sub-block of it is
    /// exactly a ramp; the corner is a block split.
    g_from: f32,
    g_to: f32,
    g_t0: u64,
    g_len: u64,
    /// Pitch handed to the voice last sub-block (incl. bend), for the ramp.
    last_pitch: f32,
    velocity: f32,
    fade_left: u32,
    steal_at: u64,
    pending: Option<Note>,
}

impl Slot_ {
    fn pitch_at(&self, t: u64) -> f32 {
        let end = self.g_t0 + self.g_len;
        if t >= end || self.g_len == 0 {
            self.g_to
        } else {
            self.g_from + (self.g_to - self.g_from) * ((t - self.g_t0) as f32 / self.g_len as f32)
        }
    }
}

const IDLE: Slot_ = Slot_ {
    active: false,
    id: NoteId(0),
    age: 0,
    stage: Stage::Release,
    env: 0.0,
    gate: false,
    g_from: 0.0,
    g_to: 0.0,
    g_t0: 0,
    g_len: 0,
    last_pitch: 0.0,
    velocity: 0.0,
    fade_left: 0,
    steal_at: 0,
    pending: None,
};

/// One sequencer slot: the module, its params (same host machinery as the
/// instrument's) and its latest telemetry snapshot.
struct SeqSlot {
    desc: &'static ModuleDesc,
    seq: Box<dyn Sequencer>,
    params: ParamSet,
    tel: Telemetry,
}

/// One modulator slot: the module, its own params (modulatable by a higher slot) and
/// its latest value and telemetry. Evaluated once per 64-frame cell, only while it
/// has a target.
struct ModSlot {
    desc: &'static ModuleDesc,
    m: Box<dyn Modulator>,
    params: ParamSet,
    tel: Telemetry,
    /// What the modulator returned in the latest cell it ran (`-1..=1`).
    value: f32,
    /// Clicks that arrived since the last cell start; delivered with the next one.
    actions: [ActionEvent; ACTIONS],
    n_actions: usize,
}

pub struct Engine {
    sr: f32,
    desc: &'static ModuleDesc,
    voices: Vec<Box<dyn Voice>>,
    slots: Vec<Slot_>,
    steal_frames: u32,
    /// Held keys in mono/legato modes, oldest first.
    stack: [Note; STACK],
    n_stack: usize,
    /// Target pitch of the latest note (glide origin for the next one).
    prev_pitch: Option<f32>,
    /// `EnvPolicy::Own`: no host ADSR; a voice lives until it reports `Done`.
    own_env: bool,
    inst: ParamSet,
    host: ParamSet,
    tel: Telemetry,
    scale: Scale,
    tempo: f32,
    bend: f32,
    clock: u64,
    /// First sample of the next block to render.
    pos: u64,
    /// The master clock: beat position is `anchor_beat` at sample `anchor_pos`,
    /// then linear at the current tempo (re-anchored when the tempo changes), so
    /// it is exact and does not depend on how blocks are split.
    anchor_pos: u64,
    anchor_beat: f64,
    seqs: [Option<SeqSlot>; SEQ_SLOTS],
    mods: [Option<ModSlot>; MODS],
    /// Per modulator slot: what choice `k + 1` of its `TARGET` means (`targets.rs`).
    tables: [Vec<(Slot, u16)>; MODS],
    /// Key/replay notes due this sub-block (offset 0: commands land on block starts).
    keys: [NoteEvent; CHAIN],
    n_keys: usize,
    actions: [[ActionEvent; ACTIONS]; SEQ_SLOTS],
    n_actions: [usize; SEQ_SLOTS],
    /// Test/harness tap: what the instrument was handed, with absolute sample
    /// times. Preallocated by `enable_tap`; full = stops recording.
    tap: Vec<(u64, NoteMsg)>,
    pending: Box<[Sched; PENDING]>,
    n_pending: usize,
    fifo: [[f32; MAX_BLOCK]; 2],
    fifo_pos: usize,
    fifo_len: usize,
    meter: [f32; 2],
    block_counter: u32,
    dropped_events: u32,
    dropped_cmds: u32,
    reported: (u32, u32),
    shared: Arc<Shared>,
}

impl Engine {
    /// Builds the engine around one voiced instrument (M1: one track).
    pub fn new(
        sample_rate: f32,
        seed: u64,
        entry: &ModuleEntry,
    ) -> Result<(Engine, Arc<Shared>), String> {
        entry.desc.validate()?;
        let Kind::Voiced { spec, .. } = entry.desc.kind else {
            return Err(format!("{}: only voiced instruments in M1", entry.desc.id));
        };
        if spec.max_voices as usize > MAX_TEL_VOICES {
            return Err(format!(
                "{}: more than {MAX_TEL_VOICES} voices",
                entry.desc.id
            ));
        }
        let ModuleInstance::Voiced(voices) = (entry.create)(&InitCtx { sample_rate, seed }) else {
            return Err(format!("{}: create() did not return voices", entry.desc.id));
        };
        if voices.len() != spec.max_voices as usize {
            return Err(format!(
                "{}: create() returned {} voices",
                entry.desc.id,
                voices.len()
            ));
        }
        let shared = Arc::new(Shared::default());
        let mut e = Engine {
            sr: sample_rate,
            desc: entry.desc,
            slots: vec![IDLE; voices.len()],
            voices,
            steal_frames: (STEAL_FADE_MS * 0.001 * sample_rate).round() as u32,
            stack: [Note {
                id: NoteId(0),
                degree: 0,
                pitch: 0.0,
                velocity: 0.0,
                from: None,
                gate: true,
            }; STACK],
            n_stack: 0,
            prev_pitch: None,
            own_env: spec.env == EnvPolicy::Own,
            inst: ParamSet::new(entry.desc.params),
            host: ParamSet::new(&HOST_PARAMS),
            tel: Telemetry::default(),
            scale: song_scale(0, 1), // C natural minor, the KEY/SCALE defaults
            tempo: crate::host_params::DEFAULT_TEMPO,
            bend: 0.0,
            clock: 0,
            pos: 0,
            anchor_pos: 0,
            anchor_beat: 0.0,
            seqs: [None, None],
            mods: [None, None, None],
            tables: [Vec::new(), Vec::new(), Vec::new()],
            keys: [NO_EVENT; CHAIN],
            n_keys: 0,
            actions: [[NO_ACTION; ACTIONS]; SEQ_SLOTS],
            n_actions: [0; SEQ_SLOTS],
            tap: Vec::new(),
            pending: Box::new(
                [Sched {
                    at: 0,
                    ev: Ev::Tempo(0.0),
                }; PENDING],
            ),
            n_pending: 0,
            fifo: [[0.0; MAX_BLOCK]; 2],
            fifo_pos: 0,
            fifo_len: 0,
            meter: [0.0; 2],
            block_counter: 0,
            dropped_events: 0,
            dropped_cmds: 0,
            reported: (0, 0),
            shared: shared.clone(),
        };
        for (i, n) in defaults_norm(entry.desc).into_iter().enumerate() {
            e.host.set_norm(i, n);
        }
        Ok((e, shared))
    }

    /// Puts a sequencer module in slot 0 (shape) or 1 (play). Control thread,
    /// before the engine starts running (swapping live is M6's `Command::Swap`).
    /// Its params start at their defaults; it is seeded from the track seed.
    pub fn set_sequencer(
        &mut self,
        slot: usize,
        entry: &ModuleEntry,
        seed: u64,
    ) -> Result<(), String> {
        entry.desc.validate()?;
        if slot >= SEQ_SLOTS || entry.desc.kind != Kind::Sequencer {
            return Err(format!(
                "{}: not a sequencer, or slot {slot} is not 0 or 1",
                entry.desc.id
            ));
        }
        let ModuleInstance::Sequencer(seq) = (entry.create)(&InitCtx {
            sample_rate: self.sr,
            seed: seed.wrapping_add(0x9E37_79B9_7F4A_7C15u64.wrapping_mul(slot as u64 + 1)),
        }) else {
            return Err(format!(
                "{}: create() did not return a sequencer",
                entry.desc.id
            ));
        };
        self.seqs[slot] = Some(SeqSlot {
            desc: entry.desc,
            seq,
            params: ParamSet::new(entry.desc.params),
            tel: Telemetry::default(),
        });
        self.rebuild_tables();
        Ok(())
    }

    /// Puts a modulator module in slot 0..3. Control thread, before the engine runs. It
    /// stays dormant (not even evaluated) until its `TARGET` host param is not OFF.
    pub fn set_modulator(
        &mut self,
        slot: usize,
        entry: &ModuleEntry,
        seed: u64,
    ) -> Result<(), String> {
        entry.desc.validate()?;
        if slot >= MODS || !matches!(entry.desc.kind, Kind::Modulator { .. }) {
            return Err(format!(
                "{}: not a modulator, or slot {slot} is not 0..{MODS}",
                entry.desc.id
            ));
        }
        let ModuleInstance::Modulator(m) = (entry.create)(&InitCtx {
            sample_rate: self.sr,
            seed: seed.wrapping_add(0xD1B5_4A32_D192_ED03u64.wrapping_mul(slot as u64 + 1)),
        }) else {
            return Err(format!(
                "{}: create() did not return a modulator",
                entry.desc.id
            ));
        };
        self.mods[slot] = Some(ModSlot {
            desc: entry.desc,
            m,
            params: ParamSet::new(entry.desc.params),
            tel: Telemetry::default(),
            value: 0.0,
            actions: [NO_ACTION; ACTIONS],
            n_actions: 0,
        });
        self.rebuild_tables();
        Ok(())
    }

    /// The target table of modulator slot `j` (the same one `oqo::session` builds).
    fn rebuild_tables(&mut self) {
        let m = Modules {
            inst: self.desc,
            seqs: [
                self.seqs[0].as_ref().map(|s| s.desc),
                self.seqs[1].as_ref().map(|s| s.desc),
            ],
            mods: [
                self.mods[0].as_ref().map(|s| s.desc),
                self.mods[1].as_ref().map(|s| s.desc),
                self.mods[2].as_ref().map(|s| s.desc),
            ],
        };
        for (j, table) in self.tables.iter_mut().enumerate() {
            *table = targets(&m, j).iter().map(|t| (t.slot, t.param)).collect();
        }
    }

    /// Records every note event handed to the instrument (absolute sample, message)
    /// into a buffer preallocated for `cap` events: for tests and the harness.
    pub fn enable_tap(&mut self, cap: usize) {
        self.tap = Vec::with_capacity(cap);
    }

    pub fn tap(&self) -> &[(u64, NoteMsg)] {
        &self.tap
    }

    /// Tests only: how long a stolen voice fades out before the new note starts
    /// (0 = restart at once, the click the fade exists to prevent).
    pub fn set_steal_fade_ms(&mut self, ms: f32) {
        self.steal_frames = (ms * 0.001 * self.sr).round() as u32;
    }

    pub fn desc(&self) -> &'static ModuleDesc {
        self.desc
    }

    /// Absolute index of the next sample the engine will render.
    pub fn pos(&self) -> u64 {
        self.pos
    }

    pub fn scale(&self) -> Scale {
        self.scale
    }

    pub fn active_voices(&self) -> usize {
        self.slots.iter().filter(|s| s.active).count()
    }

    /// Queues a command. Timed commands (`at: Some(sample)`) land on that exact
    /// sample (notes) or at the sub-block it falls in (params); `None` and
    /// past times fire at the start of the next sub-block to be rendered.
    ///
    /// The engine renders whole blocks into a small FIFO, so it can be up to 63
    /// frames *ahead* of what the caller has consumed: a command stamped inside
    /// that stretch is late by up to that much. Callers that need exact placement
    /// (offline replay) consume only up to a multiple of 64 before pushing; a live
    /// 64-frame callback is always aligned.
    pub fn push_command(&mut self, cmd: Command) {
        if let Command::SetMod {
            track: 0,
            slot,
            target,
            depth,
        } = cmd
        {
            // sugar over the two host params that hold the routing
            let j = slot as usize;
            if j >= MODS {
                self.dropped_cmds += 1;
                return;
            }
            let choice = target.map_or(0, |a| {
                self.tables[j]
                    .iter()
                    .position(|&(s, p)| s == a.slot && p == a.param)
                    .map_or(0, |i| i + 1)
            });
            let (t, d) = (mod_target(j), mod_depth(j));
            self.queue(
                None,
                Ev::SetParam {
                    slot: Slot::Host,
                    param: t as u16,
                    norm: HOST_PARAMS[t].to_norm(choice as f32),
                },
            );
            self.queue(
                None,
                Ev::SetParam {
                    slot: Slot::Host,
                    param: d as u16,
                    norm: HOST_PARAMS[d].to_norm(depth),
                },
            );
            return;
        }
        let (at, ev) = match cmd {
            Command::SetParam { addr, norm, at } if addr.track == 0 => (
                at,
                Ev::SetParam {
                    slot: addr.slot,
                    param: addr.param,
                    norm,
                },
            ),
            Command::Note { track: 0, msg, at } => (at, Ev::Note(msg)),
            Command::Action {
                track: 0,
                slot,
                phase,
                at,
            } => (at, Ev::Action { slot, phase }),
            Command::SetScale(s) => (None, Ev::Scale(s)),
            Command::SetTempo { bpm } => (None, Ev::Tempo(bpm)),
            // Swap arrives with M6; other tracks do not exist yet.
            _ => {
                self.dropped_cmds += 1;
                return;
            }
        };
        self.queue(at, ev);
    }

    fn queue(&mut self, at: Option<u64>, ev: Ev) {
        if self.n_pending == PENDING {
            self.dropped_cmds += 1;
            return;
        }
        let at = at.unwrap_or(self.pos).max(self.pos);
        let mut i = self.n_pending;
        while i > 0 && self.pending[i - 1].at > at {
            self.pending[i] = self.pending[i - 1];
            i -= 1;
        }
        self.pending[i] = Sched { at, ev };
        self.n_pending += 1;
    }

    /// Engine → control replies (drop counters). `Retired` appears with M6.
    pub fn poll_reply(&mut self) -> Option<Reply> {
        let now = (self.dropped_events, self.dropped_cmds);
        (now != self.reported).then(|| {
            self.reported = now;
            Reply::Dropped {
                events: now.0,
                commands: now.1,
            }
        })
    }

    /// Fills `l`/`r` (equal length, any length) with the next samples and
    /// publishes telemetry.
    pub fn process(&mut self, l: &mut [f32], r: &mut [f32]) {
        let n = l.len().min(r.len());
        let mut i = 0;
        while i < n {
            if self.fifo_pos == self.fifo_len {
                self.render_block();
            }
            let take = (n - i).min(self.fifo_len - self.fifo_pos);
            l[i..i + take].copy_from_slice(&self.fifo[0][self.fifo_pos..self.fifo_pos + take]);
            r[i..i + take].copy_from_slice(&self.fifo[1][self.fifo_pos..self.fifo_pos + take]);
            self.fifo_pos += take;
            i += take;
        }
        self.publish();
    }

    fn apply(&mut self, ev: Ev) {
        match ev {
            Ev::SetParam { slot, param, norm } => match slot {
                Slot::Instrument => self.inst.set_norm(param as usize, norm),
                Slot::Host => {
                    self.host.set_norm(param as usize, norm);
                    match param as usize {
                        TEMPO => {
                            let bpm = self.host.desc(TEMPO).to_plain(self.host.base(TEMPO));
                            self.set_tempo(bpm.round());
                        }
                        KEY | SCALE => {
                            self.scale = song_scale(self.stepped(KEY), self.stepped(SCALE))
                        }
                        _ => {}
                    }
                }
                Slot::Sequencer(i) => match self.seqs.get_mut(i as usize) {
                    Some(Some(s)) => s.params.set_norm(param as usize, norm),
                    _ => self.dropped_cmds += 1,
                },
                Slot::Modulator(i) => match self.mods.get_mut(i as usize) {
                    Some(Some(s)) => s.params.set_norm(param as usize, norm),
                    _ => self.dropped_cmds += 1,
                },
                _ => self.dropped_cmds += 1,
            },
            // notes enter the sequencer chain; the instrument gets what comes out
            Ev::Note(msg) => {
                if self.n_keys < CHAIN {
                    self.keys[self.n_keys] = NoteEvent { offset: 0, msg };
                    self.n_keys += 1;
                } else {
                    self.dropped_events += 1;
                }
            }
            Ev::Action { slot, phase } => {
                if let Slot::Modulator(i) = slot
                    && let Some(Some(m)) = self.mods.get_mut(i as usize)
                {
                    if m.n_actions < ACTIONS {
                        m.actions[m.n_actions] = ActionEvent { offset: 0, phase };
                        m.n_actions += 1;
                    } else {
                        self.dropped_cmds += 1;
                    }
                }
                if let Slot::Sequencer(i) = slot
                    && let Some(n) = self.n_actions.get_mut(i as usize)
                {
                    if *n < ACTIONS {
                        self.actions[i as usize][*n] = ActionEvent { offset: 0, phase };
                        *n += 1;
                    } else {
                        self.dropped_cmds += 1;
                    }
                }
            }
            Ev::Scale(s) if !s.is_empty() => self.scale = s,
            Ev::Scale(_) => {}
            Ev::Tempo(bpm) => self.set_tempo(bpm),
        }
    }

    /// A tempo change re-anchors the clock at the current sample: the beat
    /// position stays continuous and exact.
    fn set_tempo(&mut self, bpm: f32) {
        let bpm = bpm.clamp(20.0, 400.0);
        if bpm != self.tempo {
            self.anchor_beat = self.beat_at(self.pos);
            self.anchor_pos = self.pos;
            self.tempo = bpm;
        }
    }

    fn frames_per_beat(&self) -> f64 {
        60.0 / self.tempo as f64 * self.sr as f64
    }

    /// Beat position (quarter notes) at absolute sample `t` (≥ the last anchor).
    fn beat_at(&self, t: u64) -> f64 {
        self.anchor_beat + (t - self.anchor_pos) as f64 / self.frames_per_beat()
    }

    /// An event that reached the instrument (after the sequencer chain).
    fn dispatch(&mut self, ev: NoteEvent) {
        if self.tap.len() < self.tap.capacity() {
            self.tap.push((self.pos, ev.msg));
        }
        match ev.msg {
            NoteMsg::On {
                id,
                degree,
                chroma,
                velocity,
                ..
            } => self.note_on(Note {
                id,
                degree,
                pitch: self.scale.resolve(degree, chroma),
                velocity,
                from: None,
                gate: true,
            }),
            NoteMsg::Off { id } => self.note_off(id),
            NoteMsg::Bend { semitones } => self.bend = semitones,
            _ => {}
        }
    }

    /// Runs `keys` through the sequencer slots (an empty slot passes through)
    /// for the sub-block `pos..pos + n`; the result is in `out[..len]`.
    fn run_chain(&mut self, n: usize, out: &mut [NoteEvent; CHAIN]) -> usize {
        out[..self.n_keys].copy_from_slice(&self.keys[..self.n_keys]);
        let mut len = self.n_keys;
        if self.seqs.iter().all(Option::is_none) {
            return len;
        }
        let tp = Transport {
            sample_pos: self.pos,
            beat: self.beat_at(self.pos),
            tempo_bpm: self.tempo,
            playing: true,
            beats_per_bar: 4,
        };
        let scale = self.scale;
        let off = (self.pos % MAX_BLOCK as u64) as usize;
        let mut dropped = 0;
        for (i, slot) in self.seqs.iter_mut().enumerate() {
            let Some(SeqSlot {
                seq, params, tel, ..
            }) = slot
            else {
                continue;
            };
            if off == 0 {
                params.advance(MAX_BLOCK, self.sr);
            }
            params.slice(off, n, MAX_BLOCK);
            let ctx = ProcessCtx {
                frames: n,
                sample_rate: self.sr,
                transport: &tp,
                scale: &scale,
            };
            let mut buf = [NO_EVENT; CHAIN];
            let mut sink = EventSink::new(&mut buf);
            seq.process(
                &ctx,
                &params.block(),
                &out[..len],
                &self.actions[i][..self.n_actions[i]],
                &mut sink,
                tel,
            );
            dropped += sink.dropped;
            let made = sink.as_slice();
            len = made.len();
            // stable insertion sort by offset: the next stage and the instrument
            // want time order, and a stable sort keeps Off-before-On at one frame
            for (j, e) in made.iter().enumerate() {
                let mut k = j;
                while k > 0 && out[k - 1].offset > e.offset {
                    out[k] = out[k - 1];
                    k -= 1;
                }
                out[k] = *e;
            }
        }
        self.dropped_events += dropped;
        len
    }

    // ---- host settings, read where they matter. Stepped ones come from the base
    // value (they jump on their own sample, whatever the sub-block split).

    fn stepped(&self, i: usize) -> usize {
        self.host.desc(i).to_plain(self.host.base(i)).round() as usize
    }

    fn mode(&self) -> usize {
        self.stepped(MODE)
    }

    fn limit(&self) -> usize {
        (self.stepped(VOICES) + 1).min(self.voices.len())
    }

    fn glide_frames(&self) -> u64 {
        (self.host.plain(GLIDE) * self.sr).round() as u64
    }

    fn bend_now(&self) -> f32 {
        let r = BEND_RANGES[self.stepped(BEND).min(BEND_RANGES.len() - 1)];
        self.bend.clamp(-r, r)
    }

    // ---- notes

    fn note_on(&mut self, mut n: Note) {
        self.clock += 1;
        if self.mode() == MODE_POLY {
            n.from = self.prev_pitch;
            self.poly_on(n);
        } else {
            if self.n_stack == STACK {
                self.stack.copy_within(1.., 0);
                self.n_stack -= 1;
            }
            self.stack[self.n_stack] = n;
            self.n_stack += 1;
            self.mono_on(n);
        }
        self.prev_pitch = Some(n.pitch);
    }

    fn poly_on(&mut self, n: Note) {
        // same id, else a free voice (below the count limit), else steal
        let idx = self
            .slots
            .iter()
            .position(|s| s.active && s.id == n.id && s.stage != Stage::Steal)
            .or_else(|| {
                if self.active_voices() < self.limit() {
                    self.slots.iter().position(|s| !s.active)
                } else {
                    None
                }
            })
            .unwrap_or_else(|| self.steal());
        self.trigger(idx, n);
    }

    /// Mono/legato: one voice (slot 0) follows the top of the note stack.
    fn mono_on(&mut self, n: Note) {
        let s = &self.slots[0];
        if s.pending.is_some() {
            self.slots[0].pending = Some(n); // still fading out: the latest note wins
        } else if self.mode() == MODE_LEGATO && s.active && s.gate && s.stage != Stage::Steal {
            self.retarget(0, n);
        } else {
            self.trigger(0, n);
        }
    }

    fn note_off(&mut self, id: NoteId) {
        if let Some(i) = self.stack[..self.n_stack].iter().position(|n| n.id == id) {
            let was_top = i + 1 == self.n_stack;
            self.stack.copy_within(i + 1..self.n_stack, i);
            self.n_stack -= 1;
            if was_top && self.n_stack > 0 && self.mode() != MODE_POLY {
                // note memory: the key still held below takes over
                let top = self.stack[self.n_stack - 1];
                self.prev_pitch = Some(top.pitch);
                self.mono_on(top);
                return;
            }
        }
        for s in self.slots.iter_mut() {
            if s.active && s.id == id && s.stage != Stage::Steal {
                s.gate = false;
                s.stage = Stage::Release;
            }
            if let Some(p) = s.pending.as_mut()
                && p.id == id
            {
                p.gate = false;
            }
        }
    }

    /// Starts `n` on voice `idx`: at once when the voice is idle (or nearly
    /// silent), else after fading the old note out.
    fn trigger(&mut self, idx: usize, n: Note) {
        let s = &mut self.slots[idx];
        if s.active && s.env > STEAL_MIN_ENV && self.steal_frames > 0 {
            if s.stage != Stage::Steal {
                s.stage = Stage::Steal;
                s.fade_left = self.steal_frames;
                s.steal_at = self.pos + self.steal_frames as u64;
            }
            s.pending = Some(n);
        } else {
            let env = s.env;
            self.begin(idx, n, env);
        }
    }

    /// Legato: the sounding voice moves to `n`'s pitch (glide), no restart.
    fn retarget(&mut self, idx: usize, n: Note) {
        let g = self.glide_frames();
        let pos = self.pos;
        let s = &mut self.slots[idx];
        let cur = s.pitch_at(pos);
        s.g_from = cur;
        s.g_to = n.pitch;
        s.g_t0 = pos;
        s.g_len = if cur != n.pitch { g } else { 0 };
        s.id = n.id;
        s.velocity = n.velocity;
        s.age = self.clock;
    }

    /// Calls `Voice::start` and resets the slot for note `n`, envelope from `start_env`.
    fn begin(&mut self, idx: usize, n: Note, start_env: f32) {
        let pos = self.pos;
        let g = self.glide_frames();
        let old = &self.slots[idx];
        let from = n
            .from
            .or(if old.active {
                Some(old.pitch_at(pos))
            } else {
                self.prev_pitch
            })
            .unwrap_or(n.pitch);
        let bend = self.bend_now();
        let g_len = if from != n.pitch { g } else { 0 };
        // where the voice starts sounding: the glide origin, or at once the note itself
        let start_pitch = if g_len > 0 { from } else { n.pitch };
        self.slots[idx] = Slot_ {
            active: true,
            id: n.id,
            age: self.clock,
            // a note released before it started still gets its attack, then releases
            stage: Stage::Attack,
            env: start_env,
            gate: n.gate,
            g_from: from,
            g_to: n.pitch,
            g_t0: pos,
            g_len,
            last_pitch: start_pitch + bend,
            velocity: n.velocity,
            fade_left: 0,
            steal_at: 0,
            pending: None,
        };
        let pb = self.inst.block();
        let ctx = VoiceCtx {
            index: idx,
            frames: 0,
            sample_rate: self.sr,
            params: &pb,
            pitch: Ramp::flat(start_pitch + bend),
            gate: n.gate,
            env: EnvBlock {
                from: start_env,
                to: start_env,
                samples: &[],
            },
            velocity: n.velocity,
        };
        self.voices[idx].start(
            &VoiceStart {
                id: n.id,
                degree: n.degree,
                velocity: n.velocity,
                retrigger: true,
            },
            &ctx,
        );
    }

    /// Quietest voice in release, else the oldest (never one already fading out,
    /// unless every voice is).
    fn steal(&self) -> usize {
        let live = |i: &usize| self.slots[*i].active && self.slots[*i].stage != Stage::Steal;
        let quiet = (0..self.slots.len())
            .filter(live)
            .filter(|&i| !self.slots[i].gate)
            .min_by(|&a, &b| self.slots[a].env.total_cmp(&self.slots[b].env));
        quiet
            .or_else(|| {
                (0..self.slots.len())
                    .filter(live)
                    .min_by_key(|&i| self.slots[i].age)
            })
            .or_else(|| {
                (0..self.slots.len())
                    .filter(|&i| self.slots[i].active)
                    .min_by_key(|&i| self.slots[i].steal_at)
            })
            .unwrap_or(0)
    }

    /// Voices that finished fading out start their pending note.
    fn start_pending(&mut self) {
        for idx in 0..self.slots.len() {
            if let Some(n) = self.slots[idx].pending
                && self.slots[idx].steal_at <= self.pos
            {
                self.slots[idx].pending = None;
                self.begin(idx, n, 0.0);
            }
        }
    }

    fn render_block(&mut self) {
        self.start_pending();
        self.n_keys = 0;
        self.n_actions = [0; SEQ_SLOTS];
        let mut fired = 0;
        while fired < self.n_pending && self.pending[fired].at <= self.pos {
            let ev = self.pending[fired].ev;
            self.apply(ev);
            fired += 1;
        }
        self.pending.copy_within(fired..self.n_pending, 0);
        self.n_pending -= fired;
        // every cell starts a render_block: modulators run once per cell, on the global
        // grid, so what they add does not depend on how commands cut the blocks
        if self.pos.is_multiple_of(MAX_BLOCK as u64) {
            self.run_mods();
        }

        let grid_end = (self.pos / MAX_BLOCK as u64 + 1) * MAX_BLOCK as u64;
        let end = if self.n_pending > 0 {
            grid_end.min(self.pending[0].at)
        } else {
            grid_end
        };
        // the block is `pos..end`: sequencers see all of it at once (they stamp
        // events with a frame offset), the instrument is rendered in pieces
        // between the events they emit
        let start = self.pos;
        let mut out = [NO_EVENT; CHAIN];
        let n_out = self.run_chain((end - start) as usize, &mut out);
        self.fifo_pos = 0;
        self.fifo_len = 0;
        for ev in &out[..n_out] {
            let t = (start + ev.offset as u64).min(end - 1);
            self.render_until(t);
            self.dispatch(*ev);
        }
        self.render_until(end);
    }

    /// Evaluates the modulators for the cell that starts at `pos`: highest slot first
    /// (so it can move the params of a lower one before that one runs), each with a
    /// target adds `depth x value` (normalised units) to its target param. The params
    /// then smooth the base and apply it (clamp, or wrap for cyclic) in `advance`.
    fn run_mods(&mut self) {
        if self.mods.iter().all(Option::is_none) {
            return;
        }
        self.inst.clear_modulation();
        self.host.clear_modulation();
        for s in self.seqs.iter_mut().flatten() {
            s.params.clear_modulation();
        }
        for m in self.mods.iter_mut().flatten() {
            m.params.clear_modulation();
        }
        let tp = Transport {
            sample_pos: self.pos,
            beat: self.beat_at(self.pos),
            tempo_bpm: self.tempo,
            playing: true,
            beats_per_bar: 4,
        };
        let (scale, sr) = (self.scale, self.sr);
        for j in (0..MODS).rev() {
            let choice = self.stepped(mod_target(j));
            let target = choice
                .checked_sub(1)
                .and_then(|k| self.tables[j].get(k).copied());
            let depth = HOST_PARAMS[mod_depth(j)].to_plain(self.host.base(mod_depth(j)));
            let Some(ms) = self.mods[j].as_mut() else {
                continue;
            };
            ms.params.advance(MAX_BLOCK, sr);
            ms.params.slice(0, MAX_BLOCK, MAX_BLOCK);
            let n = std::mem::take(&mut ms.n_actions);
            let Some((slot, param)) = target else {
                ms.value = 0.0;
                continue;
            };
            let ctx = ProcessCtx {
                frames: MAX_BLOCK,
                sample_rate: sr,
                transport: &tp,
                scale: &scale,
            };
            let v = ms.m.process(
                &ctx,
                &ms.params.block(),
                &[],
                None,
                &ms.actions[..n],
                &mut ms.tel,
            );
            let v = if v.is_finite() {
                v.clamp(-1.0, 1.0)
            } else {
                0.0
            };
            ms.value = v;
            match slot {
                Slot::Instrument => self.inst.add_modulation(param as usize, depth * v),
                Slot::Host => self.host.add_modulation(param as usize, depth * v),
                Slot::Sequencer(i) => {
                    if let Some(Some(s)) = self.seqs.get_mut(i as usize) {
                        s.params.add_modulation(param as usize, depth * v);
                    }
                }
                Slot::Modulator(i) => {
                    // only a lower slot is ever in the table: it has not run yet
                    if let Some(Some(m)) = self.mods.get_mut(i as usize) {
                        m.params.add_modulation(param as usize, depth * v);
                    }
                }
                _ => {}
            }
        }
    }

    /// Renders the instrument up to absolute sample `target`, cutting at the
    /// exact points inside: a fade-out completing, a glide reaching its target.
    fn render_until(&mut self, target: u64) {
        while self.pos < target {
            self.start_pending();
            let mut end = target;
            for s in &self.slots {
                if s.pending.is_some() && s.steal_at > self.pos {
                    end = end.min(s.steal_at);
                }
                if s.active && s.g_len > 0 && s.g_t0 + s.g_len > self.pos {
                    end = end.min(s.g_t0 + s.g_len);
                }
            }
            let n = (end - self.pos) as usize;
            self.render(n);
            self.pos = end;
            self.fifo_len += n;
        }
    }

    fn render(&mut self, n: usize) {
        // params: smoothed once per global cell, sliced per sub-block, so
        // modules see the same values whatever the command splits (a param
        // command lands at the next cell start, at most 63 frames later)
        let off = (self.pos % MAX_BLOCK as u64) as usize;
        if off == 0 {
            self.inst.advance(MAX_BLOCK, self.sr);
            self.host.advance(MAX_BLOCK, self.sr);
        }
        self.inst.slice(off, n, MAX_BLOCK);
        self.host.slice(off, n, MAX_BLOCK);

        let a = self.host.plain(ENV_ATTACK);
        let d = self.host.plain(ENV_DECAY);
        let s = self.host.plain(ENV_SUSTAIN);
        let rel = self.host.plain(ENV_RELEASE);
        // 60 dB in `t` seconds: coefficient per sample
        let k = |t: f32| (-6.9 / (t * self.sr).max(1.0)).exp();
        let (kd, kr) = (k(d), k(rel));
        let att = 1.0 / (a * self.sr).max(1.0);
        let bend = self.bend_now();
        let (pos, steal_frames) = (self.pos, self.steal_frames.max(1) as f32);

        let mut bus = [[0.0f32; MAX_BLOCK]; 2];
        let pb = self.inst.block();
        let mut any = false;
        for (idx, slot) in self.slots.iter_mut().enumerate() {
            if !slot.active {
                continue;
            }
            any = true;
            let mut env = [0.0f32; MAX_BLOCK];
            let mut gain = [1.0f32; MAX_BLOCK];
            let env0 = slot.env;
            // Host-env release ends on the exact frame the envelope falls
            // below the floor (not at the end of the sub-block), so the cut
            // does not depend on where blocks are split.
            let mut ended = false;
            for (i, e) in env.iter_mut().enumerate().take(n) {
                if slot.stage == Stage::Steal {
                    // envelope frozen, output fades linearly to zero
                    slot.fade_left = slot.fade_left.saturating_sub(1);
                    gain[i] = slot.fade_left as f32 / steal_frames;
                    *e = if self.own_env { 1.0 } else { slot.env };
                    continue;
                }
                if ended {
                    *e = 0.0;
                    continue;
                }
                if self.own_env {
                    slot.env = 1.0;
                    *e = 1.0;
                    continue;
                }
                match slot.stage {
                    Stage::Attack => {
                        slot.env += att;
                        if slot.env >= 1.0 {
                            slot.env = 1.0;
                            slot.stage = if slot.gate {
                                Stage::Decay
                            } else {
                                Stage::Release
                            };
                        }
                    }
                    Stage::Decay => slot.env = s + (slot.env - s) * kd,
                    Stage::Release => {
                        slot.env *= kr;
                        ended = slot.env < ENV_FLOOR;
                    }
                    Stage::Steal => {}
                }
                *e = slot.env;
            }
            // exact line of the glide over this sub-block; a step (legato without
            // glide, bend) lands on the sub-block start, never smeared across it
            let from = slot.pitch_at(pos) + bend;
            let to = slot.pitch_at(pos + n as u64) + bend;
            let ctx = VoiceCtx {
                index: idx,
                frames: n,
                sample_rate: self.sr,
                params: &pb,
                pitch: Ramp::new(from, to),
                gate: slot.gate,
                env: EnvBlock {
                    from: env0,
                    to: slot.env,
                    samples: &env[..n],
                },
                velocity: slot.velocity,
            };
            slot.last_pitch = to;
            let mut sl = [0.0f32; MAX_BLOCK];
            let mut sr_ = [0.0f32; MAX_BLOCK];
            let status = self.voices[idx].process(
                &ctx,
                &mut Stereo {
                    l: &mut sl[..n],
                    r: &mut sr_[..n],
                },
                &mut self.tel,
            );
            for i in 0..n {
                let g = env[i] * gain[i];
                bus[0][i] += sl[i] * g;
                bus[1][i] += sr_[i] * g;
            }
            // (a voice that reports Done while fading out is kept until its
            // replacement note has started)
            if (status == VoiceStatus::Done || (!self.own_env && ended)) && slot.pending.is_none() {
                slot.active = false;
                slot.env = 0.0;
                self.voices[idx].reset();
            }
        }
        if !any {
            self.tel = Telemetry::default();
        }

        for c in 0..2 {
            for i in 0..n {
                let y = soft_clip(bus[c][i] * MASTER_GAIN);
                self.fifo[c][self.fifo_len + i] = y;
                self.meter[c] = self.meter[c].max(y.abs());
            }
        }
    }

    fn publish(&mut self) {
        self.block_counter = (self.block_counter + 1) & 0xff_ffff;
        let mut h = HostTelemetry {
            block: self.block_counter,
            beat: self.beat_at(self.pos) as f32,
            tempo_bpm: self.tempo,
            held: self
                .slots
                .iter()
                .filter(|s| s.active && s.gate && s.stage != Stage::Steal)
                .count() as u8,
            meter: self.meter,
            ..Default::default()
        };
        for (v, s) in h.voices.iter_mut().zip(&self.slots) {
            let fading = s.stage == Stage::Steal;
            *v = VoiceTel {
                active: s.active,
                pitch: s.last_pitch,
                env: if fading {
                    s.env * s.fade_left as f32 / self.steal_frames.max(1) as f32
                } else {
                    s.env
                },
                released: s.active && (!s.gate || fading),
                stage: match s.stage {
                    Stage::Attack => 0,
                    Stage::Decay => 1,
                    Stage::Release => 2,
                    Stage::Steal => 3,
                },
            };
        }
        self.meter = [0.0; 2];
        self.shared.module.write(&self.tel.words);
        self.shared.host.write(&h.to_words());
        let mut p = [0.0f32; PARAM_CELL];
        for (i, v) in p[..HOST_OFFSET]
            .iter_mut()
            .enumerate()
            .take(self.inst.len())
        {
            *v = self.inst.plain(i);
        }
        for (i, v) in p[HOST_OFFSET..]
            .iter_mut()
            .enumerate()
            .take(self.host.len())
        {
            *v = self.host.plain(i);
        }
        self.shared.params.write(&p);
        for (i, slot) in self.seqs.iter().enumerate() {
            if let Some(sl) = slot {
                self.shared.seq[i].write(&sl.tel.words);
                let mut q = [0.0f32; SEQ_CELL];
                for (k, v) in q.iter_mut().enumerate().take(sl.params.len()) {
                    *v = sl.params.plain(k);
                }
                self.shared.seq_params[i].write(&q);
            }
        }
        let mut values = [0.0f32; 4];
        for (i, slot) in self.mods.iter().enumerate() {
            if let Some(sl) = slot {
                self.shared.modu[i].write(&sl.tel.words);
                let mut q = [0.0f32; SEQ_CELL];
                for (k, v) in q.iter_mut().enumerate().take(sl.params.len()) {
                    *v = sl.params.plain(k);
                }
                self.shared.mod_params[i].write(&q);
                values[i] = sl.value;
            }
        }
        self.shared.mod_values.write(&values);
    }

    /// `Transport` as modules see it (sequencers arrive with M4).
    pub fn transport(&self) -> Transport {
        Transport {
            sample_pos: self.pos,
            beat: self.beat_at(self.pos),
            tempo_bpm: self.tempo,
            playing: true,
            beats_per_bar: 4,
        }
    }
}

/// Cheap tanh-like soft clip (same curve as the gesture lab's master).
pub fn soft_clip(x: f32) -> f32 {
    let x = x.clamp(-3.0, 3.0);
    x * (27.0 + x * x) / (27.0 + 9.0 * x * x)
}
