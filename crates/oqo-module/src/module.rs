//! Module descriptor, the four kinds' traits, and the per-block contexts.
//! Everything a `process` call sees is plain slices and `Copy` data.

use crate::note::{EventSink, NoteEvent, NoteId, Scale};
use crate::param::{MAX_LABEL, MAX_NAME, ParamDesc, ParamKind};

pub const MAX_BLOCK: usize = 64;
pub const PAGE_PARAMS: usize = 4;
/// One page of four, the OP-1 rule: every module has exactly one engine page.
pub const MAX_ENGINE_PAGES: usize = 1;
pub const TELEMETRY_WORDS: usize = 64;

// ---------------------------------------------------------------- descriptor

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EffectSlot {
    Colour,
    Space,
    Glue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Polarity {
    Unipolar,
    Bipolar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum EnvPolicy {
    /// Host runs a per-voice ADSR, multiplies the voice output and shows the envelope page.
    Host,
    /// The engine has its own amplitude behaviour (Plaits LPG): no host ADSR, no envelope page.
    Own,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct VoiceSpec {
    pub max_voices: u8,
    pub default_voices: u8,
    pub env: EnvPolicy,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum KeyLayout {
    /// Isomorphic scale grid: key right = +1 degree, row up = +3 degrees.
    Isomorphic,
    /// Contiguous pad grid: key N → degree N, left-to-right, bottom-to-top, no scale holes.
    Pads { cols: u8, rows: u8 },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Kind {
    Sequencer,
    /// Host-managed voices: author writes one [`Voice`].
    Voiced {
        spec: VoiceSpec,
        keys: KeyLayout,
    },
    /// Raw note events in, audio out: drum kits, samplers.
    Raw {
        keys: KeyLayout,
    },
    Effect {
        slot: EffectSlot,
    },
    Modulator {
        polarity: Polarity,
        sidechain: bool,
    },
}

#[derive(Clone, Copy, Debug)]
pub struct PageDesc {
    pub title: &'static str,
    /// Indices into `ModuleDesc::params`, strip 1..=4 left to right (≤ 4).
    pub params: &'static [u8],
}

#[derive(Clone, Copy, Debug)]
pub struct ActionDesc {
    pub name: &'static str,
}

#[derive(Clone, Copy, Debug)]
pub struct PresetDesc {
    pub name: &'static str,
    /// `(param id, PLAIN value)`; params not listed take their default.
    pub values: &'static [(&'static str, f32)],
}

/// Longest `ModuleDesc::about` (a picker card is 22 cells wide, three lines of it).
pub const MAX_ABOUT: usize = 60;

#[derive(Clone, Copy, Debug)]
pub struct ModuleDesc {
    /// Stable id for saved projects.
    pub id: &'static str,
    pub name: &'static str,
    /// One line for the module picker: what it sounds like or does, in plain words
    /// (at most [`MAX_ABOUT`] chars, no newline). Empty only in tests.
    pub about: &'static str,
    pub kind: Kind,
    pub params: &'static [ParamDesc],
    pub pages: &'static [PageDesc],
    pub action: Option<ActionDesc>,
    pub presets: &'static [PresetDesc],
    /// Names of the telemetry words in use (documentation + debug view).
    pub telemetry: &'static [&'static str],
}

impl ModuleDesc {
    /// Checks the declaration (run by the M2 harness for every module).
    pub fn validate(&self) -> Result<(), String> {
        let err = |m: String| Err(format!("{}: {m}", self.id));
        const WHY: &str = "a module has one page of four params, like an OP-1 synth \
            (four knobs, no hidden screens). Cut the least useful, or fold two related \
            ones into one strip";
        if self.params.len() > MAX_ENGINE_PAGES * PAGE_PARAMS {
            return err(format!(
                "{} params, but {WHY}: the limit is {}",
                self.params.len(),
                MAX_ENGINE_PAGES * PAGE_PARAMS
            ));
        }
        if self.pages.len() > MAX_ENGINE_PAGES {
            return err(format!(
                "{} pages, but {WHY}: put the four on one page",
                self.pages.len()
            ));
        }
        if self.about.chars().count() > MAX_ABOUT || self.about.contains('\n') {
            return err(format!("about is one line of at most {MAX_ABOUT} chars"));
        }
        if self.telemetry.len() > TELEMETRY_WORDS {
            return err("telemetry too large".into());
        }
        let mut shown = vec![false; self.params.len()];
        for (i, p) in self.params.iter().enumerate() {
            if p.name.chars().count() > MAX_NAME || p.name.is_empty() {
                return err(format!("name {:?} not 1..={MAX_NAME} chars", p.name));
            }
            if self.params[..i].iter().any(|q| q.id == p.id) {
                return err(format!("duplicate param id {}", p.id));
            }
            let ok = match p.kind {
                ParamKind::Continuous { min, max, .. } => {
                    min < max && (min..=max).contains(&p.default)
                }
                ParamKind::Bipolar { range, .. } => range > 0.0 && p.default.abs() <= range,
                ParamKind::Cyclic { period } => period > 0.0 && (0.0..period).contains(&p.default),
                ParamKind::Stepped { labels } => {
                    if let Some(l) = labels
                        .iter()
                        .find(|l| l.is_empty() || l.chars().count() > MAX_LABEL)
                    {
                        return err(format!(
                            "{}: choice label {l:?} is not 1..={MAX_LABEL} chars (the strip shows it; aim for <= {MAX_NAME})",
                            p.id
                        ));
                    }
                    labels.len() >= 2
                        && (p.default as usize) < labels.len()
                        && p.default.fract() == 0.0
                }
            };
            if !ok {
                return err(format!("bad range/default on {}", p.id));
            }
            if let Some(d) = p.detents {
                let fine = matches!(p.kind, ParamKind::Continuous { .. })
                    && !d.labels.is_empty()
                    && d.labels.len() == d.beats.len()
                    && d.beats.iter().all(|&b| b > 0.0)
                    && d.capture > 1.0;
                if !fine {
                    return err(format!(
                        "bad detents on {}: continuous params only, one label per division, capture > 1",
                        p.id
                    ));
                }
            }
        }
        for pg in self.pages {
            if pg.params.is_empty() || pg.params.len() > PAGE_PARAMS {
                return err(format!("page {} must hold 1..=4 params", pg.title));
            }
            for &i in pg.params {
                match shown.get_mut(i as usize) {
                    Some(s) if !*s => *s = true,
                    Some(_) => return err(format!("param {i} on two pages")),
                    None => return err(format!("page {} names missing param {i}", pg.title)),
                }
            }
        }
        if let Some(i) = shown.iter().position(|s| !s) {
            return err(format!(
                "param {} is on no page (unreachable)",
                self.params[i].id
            ));
        }
        for pr in self.presets {
            for (id, _) in pr.values {
                if !self.params.iter().any(|p| p.id == *id) {
                    return err(format!("preset {} names unknown param {id}", pr.name));
                }
            }
        }
        if let Kind::Voiced { spec, .. } = self.kind
            && (spec.default_voices == 0 || spec.default_voices > spec.max_voices)
        {
            return err("bad voice counts".into());
        }
        Ok(())
    }
}

// ---------------------------------------------------------------- contexts

pub struct InitCtx {
    pub sample_rate: f32,
    /// Per-track seed from the project document: all randomness derives from
    /// it, so replays and offline renders are deterministic.
    pub seed: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct Transport {
    /// Absolute sample index of the first frame of this sub-block.
    pub sample_pos: u64,
    /// Beat position (quarter notes) of the first frame.
    pub beat: f64,
    pub tempo_bpm: f32,
    pub playing: bool,
    pub beats_per_bar: u8,
}

impl Transport {
    pub fn frames_per_beat(&self, sample_rate: f32) -> f64 {
        60.0 / self.tempo_bpm as f64 * sample_rate as f64
    }

    /// Frame offset (from the start of this sub-block, fractional, may be
    /// negative) at which the clock reaches `beat`. A grid-locked module fires
    /// at `ceil(x - 1e-6)` of this for every grid beat it finds inside
    /// `0..frames`: the epsilon keeps a step that lands exactly on a sample
    /// from flipping by one when the host splits blocks elsewhere.
    pub fn frame_of_beat(&self, beat: f64, sample_rate: f32) -> f64 {
        (beat - self.beat) * self.frames_per_beat(sample_rate)
    }
}

/// Valid for one sub-block (`frames ≤ MAX_BLOCK`; any length, not a power of two).
pub struct ProcessCtx<'a> {
    pub frames: usize,
    pub sample_rate: f32,
    pub transport: &'a Transport,
    pub scale: &'a Scale,
}

/// A value over one sub-block: `from` at its start, `to` at its end;
/// [`Ramp::at`] gives the value at the end of frame `i`.
///
/// Host-made ramps (params) are slices of one straight line per global
/// 64-frame cell, so `at(i, n)` returns the same bits however the host
/// splits the cell into sub-blocks. Always use `at`, not your own lerp.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Ramp {
    pub from: f32,
    pub to: f32,
    /// Cell line (value at cell start, at cell end), the frame offset of this
    /// sub-block in the cell, and the cell length. `len == 0`: plain two-point ramp.
    c0: f32,
    c1: f32,
    off: u32,
    len: u32,
}

impl Ramp {
    /// Plain ramp from `from` to `to` over the sub-block.
    pub const fn new(from: f32, to: f32) -> Self {
        Self {
            from,
            to,
            c0: 0.0,
            c1: 0.0,
            off: 0,
            len: 0,
        }
    }

    /// Constant value.
    pub const fn flat(v: f32) -> Self {
        Self::new(v, v)
    }

    /// The sub-block `off..off + n` of a cell of `len` frames whose line runs
    /// `c0` (cell start) to `c1` (cell end). Host use.
    pub fn cell_slice(c0: f32, c1: f32, off: usize, n: usize, len: usize) -> Self {
        let l = len as f32;
        Self {
            from: c0 + (c1 - c0) * (off as f32 / l),
            to: c0 + (c1 - c0) * ((off + n) as f32 / l),
            c0,
            c1,
            off: off as u32,
            len: len as u32,
        }
    }

    /// The value at the **end** of frame `i` of this call (`n` frames): `at(n - 1, n) == to`,
    /// and the line is `from + (to - from) * (i + 1) / n`. This is by design (consecutive
    /// calls join without repeating a value: the last frame of one call is the first sample
    /// of the next call's `from`). Read it at the frame you are rendering, never ahead of it.
    pub fn at(self, i: usize, n: usize) -> f32 {
        if self.len == 0 {
            self.from + (self.to - self.from) * (i as f32 + 1.0) / n.max(1) as f32
        } else {
            self.c0 + (self.c1 - self.c0) * ((self.off as usize + i + 1) as f32 / self.len as f32)
        }
    }
}

/// The host envelope (0..=1) over one sub-block, exact per frame: `at(i, n)`
/// is the envelope the host multiplies your frame `i` by, independent of how
/// the host splits blocks. `from`/`to` are the values before frame 0 and
/// after the last frame. Under `EnvPolicy::Own` it is always 1.
#[derive(Clone, Copy, Debug)]
pub struct EnvBlock<'a> {
    pub from: f32,
    pub to: f32,
    pub samples: &'a [f32],
}

impl EnvBlock<'_> {
    /// Envelope at frame `i` (`n` is accepted so it reads like [`Ramp::at`]).
    pub fn at(&self, i: usize, _n: usize) -> f32 {
        self.samples.get(i).copied().unwrap_or(self.to)
    }
    /// A constant envelope (for tests and hosts).
    pub fn flat(v: f32) -> EnvBlock<'static> {
        EnvBlock {
            from: v,
            to: v,
            samples: &[],
        }
    }
}

/// Final PLAIN values (modulation added, smoothed, mapped) for this sub-block.
/// `from` is last sub-block's value, so modules can ramp without zipper noise.
pub struct ParamBlock<'a> {
    pub values: &'a [Ramp],
}

impl ParamBlock<'_> {
    pub fn get(&self, i: usize) -> f32 {
        self.values[i].to
    }
    pub fn ramp(&self, i: usize) -> Ramp {
        self.values[i]
    }
    /// For stepped params.
    pub fn index(&self, i: usize) -> usize {
        self.values[i].to as usize
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActionPhase {
    Press,
    Release,
}

#[derive(Clone, Copy, Debug)]
pub struct ActionEvent {
    pub offset: u32,
    pub phase: ActionPhase,
}

pub struct Stereo<'a> {
    pub l: &'a mut [f32],
    pub r: &'a mut [f32],
}

/// Latest-value snapshot, written by the DSP half once per sub-block, read by the view.
/// Counters wrap at 2^24 (f32-exact): compare with `!=`, never `>`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Telemetry {
    pub words: [f32; TELEMETRY_WORDS],
}

impl Default for Telemetry {
    fn default() -> Self {
        Self {
            words: [0.0; TELEMETRY_WORDS],
        }
    }
}

/// Most voices the host publishes in [`HostTelemetry`].
pub const MAX_TEL_VOICES: usize = 16;

/// One row of the host's voice table.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct VoiceTel {
    pub active: bool,
    /// Fractional MIDI note (incl. bend).
    pub pitch: f32,
    /// Host envelope 0..=1.
    pub env: f32,
    /// True after note-off (release stage).
    pub released: bool,
    /// Envelope stage: 0 attack, 1 decay/sustain, 2 release, 3 being stolen (fading out).
    pub stage: u8,
}

/// Generic per-track telemetry the host publishes next to the module's own
/// ([`Telemetry`]): modules need not duplicate it (contract §8). Latest value wins.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HostTelemetry {
    /// Counts published snapshots (wraps at 2^24).
    pub block: u32,
    pub beat: f32,
    pub tempo_bpm: f32,
    /// Keys/notes currently held (note-on without note-off).
    pub held: u8,
    pub voices: [VoiceTel; MAX_TEL_VOICES],
    /// Output peak since the last publish.
    pub meter: [f32; 2],
}

impl HostTelemetry {
    pub const WORDS: usize = 5 + MAX_TEL_VOICES * 5 + 2;

    pub fn to_words(&self) -> [f32; Self::WORDS] {
        let mut w = [0.0; Self::WORDS];
        w[0] = self.block as f32;
        w[1] = self.beat;
        w[2] = self.tempo_bpm;
        w[3] = self.held as f32;
        for (i, v) in self.voices.iter().enumerate() {
            let b = 5 + i * 5;
            w[b] = v.active as u8 as f32;
            w[b + 1] = v.pitch;
            w[b + 2] = v.env;
            w[b + 3] = v.released as u8 as f32;
            w[b + 4] = v.stage as f32;
        }
        w[Self::WORDS - 2] = self.meter[0];
        w[Self::WORDS - 1] = self.meter[1];
        w
    }

    pub fn from_words(w: &[f32; Self::WORDS]) -> Self {
        let mut t = HostTelemetry {
            block: w[0] as u32,
            beat: w[1],
            tempo_bpm: w[2],
            held: w[3] as u8,
            meter: [w[Self::WORDS - 2], w[Self::WORDS - 1]],
            ..Default::default()
        };
        for (i, v) in t.voices.iter_mut().enumerate() {
            let b = 5 + i * 5;
            *v = VoiceTel {
                active: w[b] != 0.0,
                pitch: w[b + 1],
                env: w[b + 2],
                released: w[b + 3] != 0.0,
                stage: w[b + 4] as u8,
            };
        }
        t
    }
}

// ---------------------------------------------------------------- the kinds

/// notes → notes. Free-running generators (tombola) simply ignore `notes`.
pub trait Sequencer: Send {
    fn process(
        &mut self,
        ctx: &ProcessCtx,
        params: &ParamBlock,
        notes: &[NoteEvent],
        actions: &[ActionEvent],
        out: &mut EventSink,
        tel: &mut Telemetry,
    );
    /// Forget everything (transport stop, swap). Real-time safe.
    fn reset(&mut self);
}

/// What the host tells a voice when it starts. (`retrigger` is always true today:
/// a legato continuation does not call `start` at all, the pitch just moves.)
#[derive(Clone, Copy, Debug)]
pub struct VoiceStart {
    pub id: NoteId,
    pub degree: i16,
    pub velocity: f32,
    /// False for a legato note: the pitch moves, do not reset phases/envelopes.
    pub retrigger: bool,
}

pub struct VoiceCtx<'a> {
    /// Which of the module's voices this is (0-based): voices share one
    /// `Telemetry`, so write only your own slice of it.
    pub index: usize,
    pub frames: usize,
    pub sample_rate: f32,
    pub params: &'a ParamBlock<'a>,
    /// Fractional MIDI note incl. glide and bend, ramped over the sub-block.
    pub pitch: Ramp,
    pub gate: bool,
    /// Host envelope 0..=1, exact per frame (under `EnvPolicy::Own`: always 1.0).
    pub env: EnvBlock<'a>,
    pub velocity: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VoiceStatus {
    Active,
    /// Voice is silent: host may reuse it (required under `EnvPolicy::Own`;
    /// under `Host` the host frees it when its envelope ends).
    Done,
}

/// One running copy of the instrument's DSP. Output is ADDED to `out`; under
/// `EnvPolicy::Host` the host multiplies by the envelope afterwards.
pub trait Voice: Send {
    fn start(&mut self, note: &VoiceStart, ctx: &VoiceCtx);
    fn process(&mut self, ctx: &VoiceCtx, out: &mut Stereo, tel: &mut Telemetry) -> VoiceStatus;
    fn reset(&mut self);
}

/// Raw note events → audio (drum kits, samplers). Host does no voice handling.
pub trait RawInstrument: Send {
    fn process(
        &mut self,
        ctx: &ProcessCtx,
        params: &ParamBlock,
        notes: &[NoteEvent],
        actions: &[ActionEvent],
        out: &mut Stereo,
        tel: &mut Telemetry,
    );
    fn reset(&mut self);
}

/// audio → audio, in place. Dry/wet is the module's own business.
pub trait Effect: Send {
    fn process(
        &mut self,
        ctx: &ProcessCtx,
        params: &ParamBlock,
        actions: &[ActionEvent],
        io: &mut Stereo,
        tel: &mut Telemetry,
    );
    fn reset(&mut self);
    /// True when the effect holds nothing audible any more (a delay whose tail has
    /// decayed): given silent input it would output silence, so the host may skip
    /// `process` for blocks of silent input. Must be cheap and never lie (the harness
    /// checks it). Default `false`: always process.
    fn silent(&self) -> bool {
        false
    }
}

/// → one control value per sub-block (`-1..=1` or `0..=1` per its polarity).
pub trait Modulator: Send {
    fn process(
        &mut self,
        ctx: &ProcessCtx,
        params: &ParamBlock,
        notes: &[NoteEvent],
        sidechain: Option<&Stereo>,
        actions: &[ActionEvent],
        tel: &mut Telemetry,
    ) -> f32;
    fn reset(&mut self);
}

/// What `create` returns. Built on the control thread (allocation allowed),
/// moved to the engine through the command ring.
#[non_exhaustive]
pub enum ModuleInstance {
    Sequencer(Box<dyn Sequencer>),
    /// `max_voices` voices, allocated up front.
    Voiced(Vec<Box<dyn Voice>>),
    Raw(Box<dyn RawInstrument>),
    Effect(Box<dyn Effect>),
    Modulator(Box<dyn Modulator>),
}

pub struct ModuleEntry {
    pub desc: &'static ModuleDesc,
    pub create: fn(&InitCtx) -> ModuleInstance,
    /// Builds the view half (control thread; the view may keep its own state).
    pub view: fn() -> Box<dyn View>,
}

// ---------------------------------------------------------------- the view half

/// Character-grid canvas (maps onto `lab_gfxscene` cells + braille dots).
/// One colour per mode, so everything is intensity `0..=1`.
pub trait Canvas {
    fn size(&self) -> (usize, usize);
    fn text(&mut self, col: usize, row: usize, s: &str, level: f32);
    /// Sub-cell dot (braille: 2×4 dots per cell).
    fn dot(&mut self, x: i32, y: i32, level: f32);
}

pub struct ViewCtx<'a> {
    /// Effective plain values (base + modulation), same numbers the DSP got.
    pub params: &'a [f32],
    pub telemetry: &'a Telemetry,
    /// Generic per-track telemetry published by the host (voice table, meters, transport).
    pub host: &'a HostTelemetry,
    /// View-side clock (seconds): animate freely, it is not audio time.
    pub time: f64,
    pub dt: f32,
}

/// Draws the module's stage (the host draws the four strip columns). May keep
/// its own state, interpolate and animate. May NOT write params, send
/// commands, read audio or block.
pub trait View {
    fn draw(&mut self, ctx: &ViewCtx, canvas: &mut dyn Canvas);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_telemetry_round_trips_through_words() {
        let mut t = HostTelemetry {
            block: 77,
            beat: 3.5,
            tempo_bpm: 120.0,
            held: 2,
            meter: [0.25, 0.5],
            ..Default::default()
        };
        t.voices[3] = VoiceTel {
            active: true,
            pitch: 52.5,
            env: 0.75,
            released: true,
            stage: 2,
        };
        assert_eq!(HostTelemetry::from_words(&t.to_words()), t);
    }
}
