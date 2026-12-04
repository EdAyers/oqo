//! The engine: pending-command queue, sample-accurate sub-block splitting,
//! voice allocation, host envelope, master stage, telemetry.
//!
//! Rendering runs on a global grid of 64-frame sub-blocks (split further at
//! every command time). The callback buffer size is therefore irrelevant: the
//! output is bit-identical whether the caller asks for 1, 64 or 4096 frames at
//! a time. Real-time rules: nothing in `process`/`push_command` allocates
//! (except dropping an unsupported `Swap`, which the live app never sends).

use crate::host_params::{
    BEND, BEND_RANGES, ENV_ATTACK, ENV_DECAY, ENV_RELEASE, ENV_SUSTAIN, GLIDE, HOST_PARAMS, MODE,
    MODE_LEGATO, MODE_POLY, VOICES, defaults_norm,
};
use crate::params::ParamSet;
use crate::shared::{HOST_OFFSET, PARAM_CELL, Shared};
use oqo_module::{
    Command, EnvBlock, EnvPolicy, HostTelemetry, InitCtx, Kind, MAX_BLOCK, MAX_TEL_VOICES,
    ModuleDesc, ModuleEntry, ModuleInstance, NoteId, NoteMsg, Ramp, Reply, Scale, Slot, Stereo,
    Telemetry, Transport, Voice, VoiceCtx, VoiceStart, VoiceStatus, VoiceTel,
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
    Action,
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
    beat: f64,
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
            scale: Scale {
                base: 48,
                mask: 0b0101_1010_1101, // C natural minor
            },
            tempo: 120.0,
            bend: 0.0,
            clock: 0,
            pos: 0,
            beat: 0.0,
            pending: Box::new(
                [Sched {
                    at: 0,
                    ev: Ev::Action,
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
            Command::Action { track: 0, at, .. } => (at, Ev::Action),
            Command::SetScale(s) => (None, Ev::Scale(s)),
            Command::SetTempo { bpm } => (None, Ev::Tempo(bpm)),
            // Swap and SetMod arrive with M5/M6; other tracks do not exist yet.
            _ => {
                self.dropped_cmds += 1;
                return;
            }
        };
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
                Slot::Host => self.host.set_norm(param as usize, norm),
                _ => self.dropped_cmds += 1,
            },
            Ev::Note(NoteMsg::On {
                id,
                degree,
                chroma,
                velocity,
                ..
            }) => self.note_on(Note {
                id,
                degree,
                pitch: self.scale.resolve(degree, chroma),
                velocity,
                from: None,
                gate: true,
            }),
            Ev::Note(NoteMsg::Off { id }) => self.note_off(id),
            Ev::Note(NoteMsg::Bend { semitones }) => self.bend = semitones,
            Ev::Note(_) | Ev::Action => {}
            Ev::Scale(s) if !s.is_empty() => self.scale = s,
            Ev::Scale(_) => {}
            Ev::Tempo(bpm) => self.tempo = bpm.clamp(20.0, 400.0),
        }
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

    fn render_block(&mut self) {
        // voices that finished fading out start their new note first, then
        // everything else due at `pos` applies before this block is rendered
        for idx in 0..self.slots.len() {
            if let Some(n) = self.slots[idx].pending
                && self.slots[idx].steal_at <= self.pos
            {
                self.slots[idx].pending = None;
                self.begin(idx, n, 0.0);
            }
        }
        let mut fired = 0;
        while fired < self.n_pending && self.pending[fired].at <= self.pos {
            let ev = self.pending[fired].ev;
            self.apply(ev);
            fired += 1;
        }
        self.pending.copy_within(fired..self.n_pending, 0);
        self.n_pending -= fired;

        let grid_end = (self.pos / MAX_BLOCK as u64 + 1) * MAX_BLOCK as u64;
        let mut end = if self.n_pending > 0 {
            grid_end.min(self.pending[0].at)
        } else {
            grid_end
        };
        // exact cut points: a fade-out completing, a glide reaching its target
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
        self.fifo_pos = 0;
        self.fifo_len = n;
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
                self.fifo[c][i] = y;
                self.meter[c] = self.meter[c].max(y.abs());
            }
        }
        self.beat += n as f64 / (60.0 / self.tempo as f64 * self.sr as f64);
    }

    fn publish(&mut self) {
        self.block_counter = (self.block_counter + 1) & 0xff_ffff;
        let mut h = HostTelemetry {
            block: self.block_counter,
            beat: self.beat as f32,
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
    }

    /// `Transport` as modules see it (sequencers arrive with M4).
    pub fn transport(&self) -> Transport {
        Transport {
            sample_pos: self.pos,
            beat: self.beat,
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
