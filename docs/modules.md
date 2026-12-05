# The oqo module contract

> **Status:** v1, accepted by Ed (M0, track `module-contract`). All open
> questions below were decided as recommended. Paper plus a
> types-only crate, [`crates/oqo-module`](../crates/oqo-module), that compiles
> the shapes and validates the eight fit-test modules. No engine yet (M1).
> Decisions already settled in `plans/roadmap.md` are not reopened here; where
> the fit test says one is wrong or incomplete it is listed under
> [Challenges](#challenges), not silently changed.

# Summary (read this, skip the rest unless curious)

**A module is DSP + params + pages + one action + a view + presets.** The
author writes plain Rust against four small traits. The host does everything
generic: stores params, smooths them, records them, modulates them, allocates
voices, runs the envelope, crossfades swaps.

```
per track:  keys ─▶ sequencer ─▶ sequencer ─▶ instrument ─▶ colour ─▶ space ─▶ track
                    (chord)      (arp)        (voices)       fx        fx
            modulator ×3, each pointing at ONE param anywhere on the track
```

**Four kinds**

| kind | in → out | examples |
|---|---|---|
| sequencer | notes → notes | chord mode, arp, tombola |
| instrument | notes → audio | saw synth, Plaits (host voices), drum kit (raw notes) |
| effect | audio → audio | delay (slot: colour / space / glue) |
| modulator | (notes, sidechain) → one control value | LFO, envelope follower, random |

**Params.** Four types: *continuous*, *bipolar* (0 at centre), *cyclic*
(wraps, no ends), *stepped* (labelled choices). The host stores each as one
normalised number `0..1`; the module receives a plain value (Hz, seconds, an
index) per ≤64-frame block, with a ramp from the previous block. Modulation is
added by the host on top of the base value; smoothing is host-side. Each
param has a stable string id (presets and saved projects use it) and a ≤7
char name (a strip column).

**Pages.** 4 params per page, ≤3 engine pages per module (≤12 params). Host
pages follow: ENV (A D S R) and, under shift, SETTINGS (mode, voices, glide,
bend) for voiced instruments; plus the track's MOD page. **One action** per
module = trackpad click (press and release are both delivered: LATCH, FREEZE,
SHAKE, RETRIG).

**Notes are scale degrees.** `NoteOn{id, degree, chroma, velocity}`; the host
resolves them to pitch with the global scale just before voices (raw
instruments get both). Chords are stacks in degree space (`+0 +2 +4`), so
chord mode and arp are scale-aware for free and chain by plain composition.

**Voices.** The author writes *one* voice. The host allocates/steals, runs a
per-voice ADSR, applies poly / mono / legato / glide. Opt-outs: engines with
their own envelope (Plaits) and raw instruments (drum kits, samplers).

**Modulation.** Base value (strip, motion recording) + up to 3 modulators per
track, one target each, depth set by the host. Modulators can't target
modulators, so there are no cycles. Control rate is the 64-frame block
(~690 Hz), no audio-rate modulation.

**Visuals.** The DSP half writes a fixed `[f32; 64]` snapshot per block
(latest value wins; events are counters, never queues). The view half draws
from params + that snapshot onto a character-grid canvas, may animate on its
own clock, and can't touch audio. Host draws the four strip columns.

**Real-time and lifecycle.** `create` may allocate; `process` never does, no
locks, no syscalls, no logging. All state is plain data, rebuildable from
params + preset. Randomness comes from a per-track seed (replays are exact).
Swaps build the new module off-thread, crossfade ~20 ms, and send the old one
back to be dropped off-thread.

**Protocol.** Control → engine: `SetParam`, `Note`, `Action`, `SetScale`,
`SetTempo`, `SetMod`, `Swap` over one `rtrb` ring. Engine → control:
`Retired`, counters, and one latest-value telemetry cell per module.

## Where the fit test bent the contract (details in [Fit test](#fit-test))

1. **Cyclic and many-option stepped params can't be absolute strips.** A
   cyclic strip's two ends are the same value; Plaits' 16 models don't fit in
   31 mm. Rule: cyclic and stepped-with-more-than-8-choices use *relative*
   strip motion (one haptic click per step for stepped). Pure surface rule.
2. **Drum kits need a pad layout, not an isomorphic grid** (the grid repeats
   notes). Instruments declare `KeyLayout::Pads{cols,rows}`; the key becomes
   `degree = pad index`.
3. **Chord mode wants modifiers** (7th/sus/inversion) but shift is the
   settings layer. `NoteOn` carries `mods` (ctrl/opt only); see Challenge 1.
4. **Plaits** opts out of the host envelope (`EnvPolicy::Own`, 1 voice) and
   has a 24-frame internal block, so `process` must accept *any* length 1..=64.
5. **Delay time can't be "free or synced"**: no param may change another's
   mapping. Split: `TIME` (stepped divisions) + `FINE` (bipolar nudge).
6. **Chains fan out notes** (chord → arp): ids are derived (`id.child(i)`), so
   no allocator is needed.
7. **The tombola is random and free-running**: contract gains a per-track seed
   and the rule "no wall clock, no hidden randomness".
8. **Per-voice state is per-voice**: the lab synth's shared vibrato LFO becomes
   one LFO per voice (voices get an `index` to write telemetry safely).

## Top decisions (Ed accepted the recommendations; full list [at the end](#open-questions))

1. **Shift** is both "settings page layer" and a note modifier for chords.
   Recommend: shift = settings only; ctrl/opt = note modifiers.
2. **Two sequencer slots per track**, not one (chord → arp needs two).
3. **Page navigation keys**: ~~←/→~~ superseded by numbered pages (number row, one key per slot; see "Amendments from the UX pass").
4. **Many-choice and cyclic params use relative strip motion** (see bend 1). OK?
5. **Is a decay/release param on page 2 acceptable?** The lab synth's DECAY was
   the most-played strip; with the host envelope it moves to the ENV page.
   Recommend: yes, ENV is always the page right after the engine page(s).

---

# 1. Vocabulary

- **Module**: a loadable unit of one kind (`ModuleDesc` + a `create` fn).
- **Track**: the fixed chain above. Slots: up to 2 sequencers, 1 instrument,
  1 colour fx, 1 space fx, up to 3 modulators. Master adds 1 glue fx.
- **Note**: an event pair On/Off sharing a `NoteId`. **Voice**: one running
  copy of an instrument's DSP playing one note.
- **Base value**: the param value set by strip/motion/preset. **Effective
  value**: base + modulation, what DSP and view see.
- **Sub-block**: the unit of processing, ≤ `MAX_BLOCK` = 64 frames. The host
  splits the callback buffer at every note/action timestamp, so the module
  sees events at frame 0 of a sub-block for voices, or with an `offset` for
  sequencers/raw (same sample-accurate scheme as `lab-audio/engine.rs`).
- **DSP half / view half**: the same module crate exports both; they only
  share the telemetry snapshot and param values.

# 2. Kinds

All four are in `crates/oqo-module/src/module.rs`. Signatures abridged:

```rust
pub trait Sequencer: Send {                      // notes → notes
    fn process(&mut self, ctx: &ProcessCtx, params: &ParamBlock, notes: &[NoteEvent],
               actions: &[ActionEvent], out: &mut EventSink, tel: &mut Telemetry);
    fn reset(&mut self);
}
pub trait Voice: Send {                          // one voice of a host-voiced instrument
    fn start(&mut self, note: &VoiceStart, ctx: &VoiceCtx);
    fn process(&mut self, ctx: &VoiceCtx /* incl. params, pitch, env */, out: &mut Stereo,
               tel: &mut Telemetry) -> VoiceStatus;
    fn reset(&mut self);
}
pub trait RawInstrument: Send {                  // drum kits, samplers
    fn process(&mut self, ctx, params, notes: &[NoteEvent], actions, out: &mut Stereo, tel);
    fn reset(&mut self);
}
pub trait Effect: Send {                         // audio → audio, in place
    fn process(&mut self, ctx, params, actions, io: &mut Stereo, tel);
    fn reset(&mut self);
}
pub trait Modulator: Send {                      // → one control value per sub-block
    fn process(&mut self, ctx, params, notes, sidechain: Option<&Stereo>, actions, tel) -> f32;
    fn reset(&mut self);
}
pub trait View { fn draw(&mut self, ctx: &ViewCtx, canvas: &mut dyn Canvas); }
```

`create(&InitCtx) -> ModuleInstance` builds the DSP half (allocation allowed;
`InitCtx` has sample rate and seed). A `ModuleEntry { desc, create }` is the
registry item; M2's `just new-module` generates one.

Kind-specific descriptor data lives in `Kind`: `Voiced{VoiceSpec, KeyLayout}`,
`Raw{KeyLayout}`, `Effect{EffectSlot}`, `Modulator{Polarity, sidechain}`.
`EffectSlot` (colour / space / glue) is a property of the effect, so the
picker only offers a delay for the space slot. Audio is **stereo planar `f32`**
(two slices); mono sources write both channels.

# 3. Params

## 3.1 Descriptor

```rust
pub struct ParamDesc {
    id: &'static str,       // stable; presets, projects, motion lanes key on it
    name: &'static str,     // ≤ 7 chars, the strip label
    kind: ParamKind,        // Continuous{min,max,curve} | Bipolar{range,curve}
                            // | Cyclic{period} | Stepped{labels}
    unit: Unit,             // display only: Hz, Seconds, Semitones, Cents, Db, Percent, Ratio, Beats
    default: f32,           // in PLAIN units (what the author thinks in)
    smoothing: Smoothing,   // Ms(5.0) default; Snap for stepped
    modulatable: bool,      // true except stepped
}
```
Curves: `Linear`, `Exp` (equal travel = equal ratio; cutoff, rate), `Pow(k)`
(resolution at the low end; drive, vibrato). Const constructors
(`ParamDesc::continuous(...)`) make declarations one line each. `Unit` and the
labels give the screen its text with no per-module formatting code (and nothing
in the descriptor is a function pointer, so it stays serialisable and
WASM-friendly). Extra `Unit`s can be added later (`#[non_exhaustive]`).

Param ids are unique per module, names ≤ 7 chars, every param on exactly one
page, defaults in range: `ModuleDesc::validate()` checks all of it and M2's
harness runs it for every module.

## 3.2 The four types and what each means to host and surface

| type | normalised | module sees | strip behaviour | modulation | motion record |
|---|---|---|---|---|---|
| continuous | `0..1` | plain (curve applied) | absolute | clamp | stream |
| bipolar | `0.5` = 0, centre detent | `-range..range` | absolute, centre haptic | clamp | stream |
| cyclic | `[0,1)` wraps | `[0, period)` | **relative** (no ends); smoothing takes the short way round | wraps | stream |
| stepped | `i/(n-1)` | the index as `f32` (`ParamBlock::index`) | absolute with `n ≤ 8` zones, **relative** one-click-per-step above that | off by default | events |

This keeps the standard surface (four absolute strips) while not locking out
twist, scroll or XY later: the surface only ever *writes normalised base
values*; which gesture does it is a host-side layer (`PageDesc` can later get
a `surface` hint, `#[non_exhaustive]`, without touching the DSP contract).

## 3.3 The pipeline (per param, per sub-block, all host-side)

```
base (norm)  ──smooth (one-pole, on BASE only)──┐
modulators: Σ depth × m, m ∈ [-1,1] or [0,1] ──┴─▶ add ─▶ clamp (cyclic: wrap) ─▶ map to plain ─▶ Ramp{from: previous sub-block, to}
```
- Smoothing applies to the base only, so strip jumps (absolute strips jump)
  are smoothed while a modulator isn't blurred. Modulators are evaluated once
  per sub-block; the `Ramp` removes the stair-steps.
- Depth is in normalised units: depth 1.0 = the modulator can sweep the whole
  strip travel; a bipolar LFO at depth 0.25 swings ±¼ of the range around base.
- The module gets `ParamBlock { values: &[Ramp] }`: `get(i)` = end value,
  `ramp(i)` for per-sample interpolation, `index(i)` for stepped.
- **No param's mapping, range or labels may depend on another param's value.**
  Its *sonic* effect may (Plaits' TIMBRE per MODEL; Ed, after the dsp round);
  decompose when a split reads better (see the delay).
- Params the module doesn't declare don't exist; the host's own params (ENV,
  SETTINGS) are an identical `ParamDesc` list under `Slot::Host`, so they are
  recordable, modulatable and preset-able by the same code.

## 3.4 Presets

`PresetDesc { name, values: &[(param id, plain)] }`: unlisted params take
defaults. Factory presets are static; user presets are the same shape in the
project document. Loading = a batch of `SetParam` (so it smooths, no click).
Non-param state (step patterns, chop points) is **not** in v1: see open
question 8.

# 4. Pages, strips, the action

- A page = a title and 1..4 param indices (`PageDesc`). Each param is on
  exactly one page. A module has ≤ 3 engine pages: more than 12 params is
  "two modules".
- Page order for a voiced instrument: **engine page(s) → ENV (A D S R) →**
  (shift layer) **SETTINGS**. The track also has a **MOD** page: strips 1–3 are
  the *depths* of modulator slots 1–3 (bipolar), strip 4 unused for now.
  The target of each modulator is assigned by gesture (M5).
- Host SETTINGS: `MODE` (poly / mono / legato), `VOICES` (1..max),
  `GLIDE` (0..2 s), `BEND` (±1/2/7/12 st). Under `EnvPolicy::Own` there's no
  ENV page and no VOICES; raw instruments have neither page.
- Shift here is a layer of technical settings, not performance: no hidden
  *performance* layers, as decided.
- **One action** per module (`ActionDesc{name}`): the trackpad click. Delivered
  as `ActionEvent{offset, Press|Release}`, so "tap/re-roll" ignores Release and
  "hold to freeze" uses both. A per-strip "encoder press" can be added later as
  a new field on the event (events are `#[non_exhaustive]`-friendly structs).
  Actions are not params: they are not smoothed or modulated, and Phase 3 will
  need to decide whether the looper records them (they are events with a time).

# 5. Notes

```rust
NoteMsg::On { id: NoteId, degree: i16, chroma: i8, velocity: f32, mods: Mods }
NoteMsg::Off { id }     NoteMsg::Bend { semitones }       // #[non_exhaustive]
NoteEvent { offset: u32 /* frame in the sub-block */, msg }
```
- **Degree** is relative to the scale's base note, negative allowed; **chroma**
  is a semitone offset *after* scale lookup (accidentals, chromatic mode).
- **Scale** = `{ base: u8 (MIDI), mask: u16 (pitch-class set) }`, `Copy`, sent
  as one command. `Scale::resolve(degree, chroma) -> f32` (fractional MIDI).
  A 7-note scale has 7 degrees per octave, a pentatonic 5; chromatic is just
  the 12-note scale. Tested in `oqo-module`.
- **Where resolution happens**: just before voices. Sequencers work in degrees
  (so a chord is `d, d+2, d+4` in any scale and "transpose" is `d+k`).
  `Voice`s get a resolved fractional pitch (ramped, with glide and bend).
  `RawInstrument`s get the `NoteEvent` (degree, chroma) and read
  `ctx.scale.resolve` if they want pitch.
- **Keyboard layer** (host, `Session`): key → `NoteOn` using the instrument's
  `KeyLayout`: `Isomorphic` (key right = +1 degree, row up = +3 degrees, i.e.
  a fourth in a 7-note scale) or `Pads{cols,rows}` (key N → degree N, no
  holes). Octave shift is a keyboard-layer matter, not a module one.
- **`NoteId`** (u64) is allocated by the source (keyboard counter, sequencer).
  A sequencer that fans out derives ids with `id.child(i)` (`id << 4 | i`), so
  chord → arp needs no allocator and stays deterministic. Rule: a sequencer
  emits exactly one `Off` for every `On` it emitted, including when its input
  `Off` arrives or when it is `reset`/swapped (the host also tracks sounding ids
  per source and force-releases on swap).
- **How a sequencer sees notes**: its input slice is the events from upstream
  (keys or the previous sequencer) for this sub-block, in order; its output
  goes to the next slot or to the instrument. Output goes into a fixed-capacity
  `EventSink`; overflow drops and counts (reported via `Reply::Dropped`).
  Free-running generators ignore the input.
- **Chaining** = composition; there is nothing to configure. Order matters and
  is the slot order. Fixed 2 sequencer slots per track (open question 2).
- `mods` carries ctrl/opt held at key-down (not shift; see Challenge 1).

# 6. Voices

Applies to `Kind::Voiced`. The author writes one `Voice`; `create` returns
`max_voices` of them in a `Vec<Box<dyn Voice>>` (allocated up front).

- **Allocation**: reuse the voice with the same `NoteId`, else a free voice,
  else steal: quietest voice in release, else oldest. Count limit =
  `VOICES` setting. A stolen voice is not cut: it fades out over 3 ms (host
  gain, linear; the envelope is frozen) and only then does the host call
  `start` for the new note, so `start` may reset anything without clicking.
- **Host envelope** (`EnvPolicy::Host`, default): per-voice ADSR, run by the
  host, params on the ENV page. The host multiplies the voice's output by it
  and passes it as `ctx.env: Ramp` too, so a voice can use it for a filter
  sweep (`ENV` amount param in the saw synth). A voice is freed when its
  release has ended. Velocity is passed to the voice, the module decides what
  it does (amp, brightness).
- **Mono / legato / glide**: host policy, settings `MODE`, `GLIDE` on the
  SETTINGS page. Mono = one voice following the top of a 16-deep note stack
  (last-note priority, note memory: releasing the top key returns to the key
  still held below it); every note change re-attacks (via the steal fade).
  Legato = same, but while any key is held the envelope is not retriggered and
  `start` is **not called**: the pitch simply moves (the voice must not need to
  know). `GLIDE` is constant-time and linear in semitones (amendment 11); the
  voice receives it as `ctx.pitch: Ramp` (fractional MIDI incl. bend).
- **Opt-out of the envelope** (`EnvPolicy::Own`): no host ADSR, no ENV page,
  `ctx.env` = 1; the voice reports `VoiceStatus::Done` when silent. For Plaits
  (LPG), or a pluck.
- **Raw interface** (`Kind::Raw`): the module gets `NoteEvent`s and does its own
  everything; no voice stack, envelope page or SETTINGS page. Drum kits,
  samplers, slicers.
- **Per-voice modulation (later)**: voices already get `ctx.index`, and
  `VoiceCtx.params` is a `ParamBlock` that today is the same for every voice;
  per-voice mod would pass a different block per voice, with modulators publishing `ControlOut::PerVoice`
  keyed by `NoteId` (the same idea as CLAP's per-note modulation). Nothing in
  the module trait changes.

# 7. Modulation

- `Kind::Modulator{polarity, sidechain}` produces one `f32` per sub-block
  (`-1..1` or `0..1`).
- Up to **3 modulator slots per track**, each with **one target** (any
  modulatable param of the track's sequencers, instrument, host params or
  effects, but **not another modulator's params**: this makes cycles
  impossible by construction) and a **depth** (host setting `-1..1`, not
  modulatable or recordable).
- Modulators may receive the track's note events (key-sync, envelope
  generators) and an optional **sidechain**: the stereo output of another
  track's *previous* sub-block (one block of latency, ~1.4 ms, so track order
  and feedback never matter).
- A modulator's own params are ordinary base-value params: motion-recordable
  (record the LFO's RATE for the wobble), not modulatable.
- The host evaluates order per sub-block: modulators → sequencers →
  instrument → colour → space.
- Target assignment UX is the M5 prototype; the contract only needs
  `SetMod{track, slot, target: Option<ParamAddr>, depth}`.
- Control rate is the sub-block (≤ 64 frames, up to 689 Hz); no audio-rate
  modulation (FM is an instrument's job).

# 8. Telemetry and the view half

```rust
pub struct Telemetry { pub words: [f32; 64] }   // 256 bytes
```
- The DSP half fills it once per `process`. The host publishes the latest
  snapshot of every module to a per-slot cell (triple buffer or seqlock;
  never a queue). The view reads the newest value every frame, so a slow UI
  never back-pressures audio and a dropped frame loses nothing.
- **Events are counters**, not queue items: `hits += 1` per ball bounce; the
  view compares with what it saw last frame (counters wrap at 2^24, compare
  with `!=`). Peak/level values are max-since-last-publish.
- Voiced instruments: voices share one struct and write their own slice by
  `ctx.index`. The host additionally publishes **generic telemetry** per track
  (held notes, voice table of pitch/env, output meters, transport beat), so modules
  needn't duplicate it.
- `ModuleDesc.telemetry` names the words in use (docs + a debug view). 64 words
  is enough for everything in the fit test (tombola 8 balls × xy + extras =
  ~22, drum kit 16 pads × 2 = 32, scope of 32).
- **View** (`trait View`, same crate): `draw(&mut self, &ViewCtx, &mut dyn Canvas)`
  draws the module's *stage*; the host draws the four strip columns in the
  same screen regions as the trackpad zones. `ViewCtx` = effective plain
  param values (the same numbers the DSP got), the telemetry snapshot, a
  view clock `time`/`dt`. `Canvas` = size, `text(col,row,&str,level)`,
  `dot(x,y,level)` (braille sub-cell, 2×4 per cell); one colour per mode, so
  everything is intensity (matches `lab-gfxscene`, which only supports one
  colour per mode).
- **May**: keep its own state (history rings, particle positions), animate and
  interpolate between telemetry frames on its own clock, draw as much as it
  likes within its area. **May not**: write params, send commands, read audio,
  block, depend on frame rate for anything audible. Headless: render a frame
  → PNG, deterministic given (params, telemetry, time).

# 9. Lifecycle and real-time rules

| phase | thread | rules |
|---|---|---|
| `create(&InitCtx)` | control | may allocate/load assets; must not start threads or keep handles. Everything `process` needs is allocated here (delay lines at max time, voices, RNG seeded from `InitCtx.seed`). |
| `process` / `Voice::process` | audio | **no allocation, no locks, no syscalls, no logging, no panics, no unbounded loops.** `assert_no_alloc` in the engine; rtsan once it exists. FTZ/DAZ set by the host on the audio thread (denormals). |
| `reset` | audio | clear state, no allocation; used on transport stop and swap. |
| drop | control | modules are never dropped on the audio thread (`Reply::Retired`). |

Further rules, each checkable by the M2 harness:
- **Plain-data state.** No pointers out, no globals, no thread-locals, no wall
  clock, no hidden randomness: all RNG state lives in the module, seeded from
  `InitCtx.seed`. Same inputs ⇒ same output, so replays are exact.
- **Rebuildable**: state can always be reconstructed from params + preset
  (+ held notes). That is what makes swaps and hot reload possible.
- **Chunk independence**: output must not depend on how the host splits the
  buffer into sub-blocks (≤ tolerance: bit-exact for synthesis, -90 dB for
  anything with internal blocking, like Plaits' 24 frames). `process` accepts
  any `frames` in `1..=64`; the module carries any remainder itself.
- **Bounded cost**: harness measures p99 CPU per block against a budget.
- **Output sanity**: finite, within ±8, not stuck at DC.

**Swaps.** (`Command::Swap`) The control side builds the new instance
(`create`), sets its params from the host's current values (the host holds
them, so there's no "restore"), and sends it. The engine runs old and new
in parallel for ~20 ms with a linear crossfade (2× cost briefly), then returns
the old via `Reply::Retired`. Carried across a swap: **params + held notes**
(the host replays `NoteOn` for held ids into the new instrument/sequencer).
Sequencer swaps don't crossfade; the host force-releases the notes that the old
one still has sounding downstream. Modulator swaps lerp the control value.
Same machinery serves hot reload (Phase 4); rollback = keep the old instance
(open question 9 on effect tails).

# 10. Engine ⇄ control protocol

One `rtrb` ring each way in one process now; splitting processes later is a
transport change. Types in `crates/oqo-module/src/proto.rs`.

```rust
enum Slot { Sequencer(u8), Instrument, Colour, Space, Modulator(u8), Host, Master }
struct ParamAddr { track: u8, slot: Slot, param: u16 }

// control → engine; `at` is a host-clock sample index, None = next sub-block
enum Command {
    SetParam { addr, norm, at }, Note { track, msg, at }, Action { track, slot, phase, at },
    SetScale(Scale), SetTempo { bpm },
    SetMod { track, slot, target: Option<ParamAddr>, depth },
    Swap { track, slot, module: ModuleInstance, params_norm: Vec<f32> },   // pointer handoff, not copied
}
// engine → control
enum Reply { Retired(ModuleInstance), Dropped { events, commands } }
// + per-slot latest-value cells: Telemetry, effective param values, host telemetry
```

- **`Session` stays a pure function of the input log**, as in `lab-gesture`:
  `feed(InputEvent) → Command*`. Key → `Note` (layout + scale-lock live here),
  touch → `SetParam`, click → `Action`. Record/replay needs no new log type;
  replay → WAV + PNG is the same offline engine. The commands, not the raw
  events, are what the engine sees.
- **Timing**: `Note`/`Action` are placed on the exact sample (sub-block split);
  `SetParam` applies at the start of the sub-block it falls in (≤1.45 ms).
- All commands but `Swap` are `Copy`-able plain data; `Swap` is the one place
  an owning pointer crosses, and the old module comes back, never freed on the
  audio thread.
- Master transport: `SetTempo` plus play/stop; `Transport` handed to every
  module is `{sample_pos, beat, tempo_bpm, playing, beats_per_bar}`.

# 11. Hosting forward-compat

Hosting (dylib vs WASM vs Faust) is Phase 4, but nothing in the contract rules
WASM out: all call arguments are slices and `Copy` structs, descriptors are
static data without function pointers, state is plain data, and there is no
shared mutable memory between modules and host. A WASM host would implement
`Sequencer`/`Voice`/... as thin trampolines over the same fixed structs. The
traits are Rust-first because M1–M2 must be fast to write; the data layout is
what we freeze.

# Amendments from M1 (engine skeleton) and M2 (authoring)

Found while implementing the host (`crates/oqo-engine`); these override the
sections above where they disagree. Source: `plans/engine.md`.

1. **Building the view:** `ModuleEntry` has `view: fn() -> Box<dyn View>`.
2. **Host telemetry:** `ViewCtx.host: &HostTelemetry` (`block, beat,
   tempo_bpm, held, voices: [VoiceTel; MAX_TEL_VOICES], meter`), with
   `VoiceTel { active, pitch, env, released }`.
3. **Telemetry hygiene (§8):** per-voice telemetry words go stale when a
   voice ends; the host zeroes a module's telemetry only when all voices are
   idle. Views must check `host.voices[i].active` before trusting per-voice
   words.
4. **Timing (§10), stricter:** the engine splits sub-blocks at every command
   time, so `SetParam` lands on its own sample too. Rendering is on a global
   64-frame grid, so output doesn't depend on callback size; a command stamped
   inside the ≤63-frame look-ahead lands late, never early.
   `Command::set_at` re-stamps timed commands (replay).
5. **Voices see split-independent values (revised in M2).** The host renders
   on a global 64-frame grid and also cuts at command times; modules never
   see either. `VoiceCtx.env` is an `EnvBlock`: the host envelope exactly per
   frame (`env.at(i, n)`, `from`, `to`), the same numbers the host multiplies
   the output by. Params are smoothed once per 64-frame cell; each `Ramp` is a
   slice of that cell's line, so `ramp.at(i, n)` is bit-identical however the
   cell is cut (stepped params jump at the cell start). A param command lands
   at the next cell start (≤63 frames, ~1.3ms); note events stay
   sample-exact. Host-envelope voices are freed on the exact frame their
   envelope falls below 1e-4. `Ramp` fields are private (`Ramp::new/flat`).
   The harness `chunks` check compares against the unsplit render at 1e-4 of
   peak.
6. `Voice::start` gets a `VoiceCtx` with `frames = 0`; params/pitch/env valid.
7. **`Swap` must not free on the audio thread** (`assert_no_alloc` aborts on
   frees). For M6: params travel inside the module box or a fixed array, and
   old module + any heap data go back via `Reply::Retired`.
8. `Unit` may gain `Q` (it's `#[non_exhaustive]`).
9. **`EnvPolicy::Own`** is honoured: no host ADSR; the voice lives until it
   reports done.
10. **Actions (for M4):** a module must ignore a `Release` it never saw a
   `Press` for (the harness uses no-op releases to force splits).

11. **Glide is constant-time and linear in semitones** (not a one-pole, §6):
    the pitch reaches the new note exactly `GLIDE` after it, so a sub-block of
    the glide *is* a `Ramp` (the corner where it arrives is a block split).
    `ctx.pitch.at(i, n)` is therefore exact however the host cuts the block;
    a voice must derive its frequency from it per frame (`exp2` per sample,
    or only while `pitch.from != pitch.to`), not interpolate Hz between
    `from` and `to`. Glide applies in every mode: a note starts at the
    previous note's pitch (in poly too, each new voice from the latest note;
    in mono/legato from the sounding voice). A pitch *step* (legato with no
    glide, bend) lands on its own sub-block start.
12. **Steal fade and `start`** (§6): fade 3 ms, then `start` on the same
    instance. The fade end is an engine-internal split point like a command
    time, so renders stay independent of callback size. A note released before
    its voice finished fading still sounds (attack, then release): nothing is
    dropped. `Engine::set_steal_fade_ms` exists for tests (0 = hard restart).
13. **`VoiceStart.retrigger` is always `true`**: legato continuation is the
    host's business and does not call `start` (the brief's "every module gets
    them for free"). The field stays for a future "voice wants to know".
14. **Host params** (`Slot::Host`) are now `env.a/d/s/r` (ENV page) and
    `mode` (poly/mono/legato), `glide`, `voices` (1-8), `bend` (0,1,2,5,7,12,24
    st) on SETTINGS. SETTINGS is the shift layer of ENV (holding shift on
    ENV shows it; shift+←/→ from any page jumps to the host pages). A module
    with `EnvPolicy::Own` has no ENV page; SETTINGS is then an ordinary last
    page of the ring, and a one-voice module's SETTINGS has no VOICES strip.
    `VOICES` starts at the module's `default_voices` (`defaults_norm`), clamped
    to `max_voices`; mono/legato ignore it. `BEND` clamps `NoteMsg::Bend`
    (still sent by nobody, open question 6).
15. **`VoiceTel.stage`** (0 attack, 1 decay/sustain, 2 release, 3 being
    stolen): lets a view place a voice on the envelope. `released` is also true
    while stolen. Host telemetry grew from 71 to 87 words.
16. **A module's own filter-amount param is not ENV.** The ENV page is the
    host's and identical for every module; SAW's "how far the envelope opens
    the filter" stays a module param on its engine page, relabelled `SWEEP` so
    the strip is not confused with the ENV page.

How to write a module in practice: [`writing-modules.md`](writing-modules.md).

# Amendments from M4 (sequencers)

Source: `plans/sequencers.md`. These override earlier sections where they
disagree.

1. **Sequencer hosting (§5, §10)**: the engine runs `keys > slot 0 > slot 1 > instrument`; an empty
   slot copies its input. Notes enter at sub-block starts (commands cut blocks); each stage's
   output is stable-sorted by `offset` and the instrument is rendered in pieces between the final
   events, so chained notes are sample-exact. `Engine::set_sequencer(slot, entry, seed)` (control
   thread, before running; swapping live stays `Command::Swap`, M6). Seeds are per track and slot.
   Sink capacity is 64 events per stage per sub-block; overflow counts into `Reply::Dropped`.
2. **Clock (§10)**: beat position is `anchor_beat + (sample - anchor_pos) / frames_per_beat`,
   re-anchored when the tempo changes (exact, independent of block splits). `Transport` is
   unchanged; added `Transport::frame_of_beat(beat, sr)` and the rule "fire grid steps at
   `ceil(x - 1e-6)`". `playing` is always true.
3. **Host params (amendment 14)**: `Slot::Host` grows TEMPO, KEY, SCALE (indices 8-10; `HOST_PARAMS`
   has 11) = the SONG page. The engine derives tempo and the global `Scale` from them;
   `Command::SetScale/SetTempo` still work (tests, harness) but the session uses params. `Unit::Bpm`
   added. `Command::SetTempo` has no `at` (applies at the next sub-block); the param route is timed.
4. **Actions (amendment 10)**: `Command::Action { slot: Sequencer(i), phase }` reaches that slot's
   `actions` at the start of the sub-block it lands in (offset 0). Instrument/Host-slot actions are
   ignored (the harness uses them as no-op splits).
5. **Telemetry / snapshot**: `Shared.seq[i]` and `seq_params[i]` (12 words) per slot, in
   `Snapshot.seq`; the view of a sequencer page gets its own params and telemetry as `ViewCtx`.
6. **Page and key map (open question 3, amended)**: ring = instrument pages, ENV, shape pages,
   play pages; shift+←/→ = ENV then SONG; SETTINGS = shift layer of ENV (as before). Space = click
   stand-in, Tab = tap tempo.
7. **Ids**: generated notes use `(1 << 40) | n`; derived notes `id.child(i)` (i < 16). A sequencer
   emits exactly one Off per On (including cancelling pending strum notes); the harness enforces it.
8. **Sequencer harness (§9 "each checkable")**: balanced, grid, params, chunks, determinism,
   realtime, cpu, view, as in writing-modules.md §7. Chunk independence for sequencers = same notes
   at the same samples for any callback size and any sub-block cut; consequence for authors: merge
   input events and steps in time order.
9. Not built (needs M6): force-releasing a slot's sounding notes on swap; sequencer hot swap.
10. `NoteMsg` stream into the engine is bounded at 64 events per sub-block (a block of commands
    that land together, e.g. a huge replay chord, drops the rest and counts them).

# Amendments from M5 (modulation)

Source: `plans/modulation.md`; design in `plans/roadmap.md` "Modulation". Routing is host-owned (ROUTING = shift layer of each modulator page, TARGET + DEPTH are host params); this **replaces the MOD page of depths in §4** and "depth not recordable".

1. **§3/§4 host params 11 → 17**: `mod1..3.target` (stepped, 64 labels: choice 0 = OFF, choice `k` =
   entry `k-1` of that slot's target table) and `mod1..3.depth` (bipolar ±1, **not modulatable**).
   Host pages: `ROUTING` per modulator (`host_params::ROUTING_PAGES`) = the shift layer of that
   modulator's pages. Replaces "a MOD page with depth strips" in §4.
2. **§7 modulation as built**: `Command::SetMod` is sugar over the two host params (the engine
   looks the target up in the table); `Slot::Modulator(i)` addresses a modulator's own params and
   actions. The engine runs `run_mods` at the first block of every 64-frame cell: highest slot
   first, `process(frames = 64, notes = [], sidechain = None, actions since the last cell)`, the
   value clamped to the polarity range (NaN → 0), added as `depth × value` in normalised units to
   the target's base after smoothing (then clamp/wrap), and the param ramps from the previous
   cell's end value to the new one over the cell.
3. **§7 "not another modulator's params" relaxed**: slot j may target params of slots i < j. The
   target table (`oqo_engine::targets`) is, in order: shape/play sequencer params, instrument
   params, ENV a/d/s/r, GLIDE, then lower modulators' params; stepped params are never targets;
   at most 63 entries.
4. **Engine API**: `Engine::set_modulator(slot, entry, seed)` (control thread, before running;
   seed per track and slot); a slot with a module but TARGET OFF is not evaluated. `Swap` is still
   M6.
5. **Telemetry/snapshot**: `Shared.modu[3]`, `mod_params[3]`, `mod_values`; `Snapshot.mods: [ModSnapshot; 3]`
   (telemetry, effective params, value); the effective-param cell grew from 32 to 40 words (host
   params cell = 24 words). `Unit::Degrees` added.
6. **View**: the host owns row 0 of a modulator's stage (target, depth, `shift: ROUTING`); the
   module's `View` gets the stage minus that row. No `ViewCtx` change. §13.7's scrolling trace
   became "a pure function of params + telemetry (value, phase, last 8 random draws) + tempo".
7. **§13.7 as built**: params RATE, SYNC (8 choices), SHAPE (6), SKEW, PHASE; pages WAVE and PHASE;
   action RETRIG; telemetry value, phase, draw counter, 8 draws.
8. **Surface**: hold 1/2/3 + strip, grave toggles the picker mode, Space is the dice while the
   picker is open, Space on a modulator page clicks its action, ←/→ on ROUTING returns to the
   modulator. `Session` is still a pure function of the log (the picker's dice is a seeded xorshift).
9. **Authoring/harness (§9 "checkable")**: modulator checks `range moves params chunks determinism
   realtime cpu view`; modulators must be called with any 1..=64 frames and advance by `ctx.frames`;
   harness exposes `modulator::drive` for tests.

# Amendments from M6 (effects and live swaps)

Source: `plans/effects.md`. These override earlier sections where they disagree.

1. **Slots (§1, §2, §10)**: `Slot::Colour` and `Slot::Space` (per track) and `Slot::Master`
   (the glue slot) address an effect's params and actions. Signal path as built:
   instrument > colour > space > master gain > glue > soft clip. An empty slot is a bypass,
   bit-identical to a build without effects. `Engine::set_effect(slot 0/1/2, entry, seed)`
   fills one before the engine runs; `oqo_engine::slot_seed` is the seed rule the session
   shares for modules it builds for a live swap.
2. **`Effect::silent(&self) -> bool`** (default `false`): the module holds nothing audible, so
   the host may skip `process` on blocks of exactly silent input. The harness checks it never lies.
3. **`Command::Swap { track, slot, desc, module, params_norm: [f32; MAX_SWAP_PARAMS = 12], at }`**
   and **`Command::Clear { track, slot, at }`** (empty an effect or sequencer slot): the descriptor
   travels with the module (the engine builds param storage from it); params are a fixed array,
   not a `Vec`, because consuming a `Vec` on the audio thread would free it. Both are timed like
   notes (`Command::set_at`). Entries past `desc.params.len()` are ignored; a module with more
   than 12 params is rejected.
4. **No frees on the audio thread (amendment M1.7, now built)**: param storage (`ParamSet` has
   room for 12 and is re-pointed with `load`), a pool of 16 spare sets, voice-slot storage, the
   swap queue (8) and the retire queue (16) are allocated at start; every module that leaves
   comes back as `Reply::Retired` (call `poll_reply` until `None`; the live app has a reaper
   thread). If a queue is full the module is returned/rejected, never dropped; as a last
   resort it is leaked (`mem::forget`), never freed. `assert_no_alloc` (which also forbids
   frees) covers a run containing every kind of swap.
5. **What a swap does, per kind** (20 ms = `SWAP_FADE_MS`):
   - *Instrument*: the old voices keep sounding beside the new ones (the engine swaps its
     instrument fields with a stored bank to render both) with an equal-power crossfade,
     per sample from the swap sample, so it is independent of block cuts. Held notes (tracked at
     the instrument's input) are replayed into the new instrument. If nothing sounds the old
     one is retired at once. Host params (ENV, SETTINGS) are the track's, not the instrument's:
     they stay.
   - *Effect*: the new module and the old (or the dry signal, from an empty slot; or to dry, for
     `Clear`) run on the same input and crossfade equal-power. The new one starts from a fresh
     `create`; the old tail is cut (open question 9 stands).
   - *Sequencer*: no crossfade. The engine tracks the notes held at the input of each stage;
     the new module is sent `NoteOn` for the held ones (before this block's events) and the next
     stage is sent `Off` for everything the old module had sounding (M4 item 9, built).
   - *Modulator*: the value lerps from the old module's last one over 20 ms (15 cells).
   A second swap of the same slot within 20 ms cuts the first fade short.
6. **Modulator targets across swaps**: the target table is now, in order, sequencers,
   instrument, ENV and GLIDE, **colour, space, glue**, then lower modulators; effect params that
   are modulatable are in the picker map as one column per module. After any swap
   (`targets::remap_choice`, same function in the engine and the session) each TARGET follows
   its param to the same slot and **param id** in the new module, else it goes OFF. Tables are
   refilled in place (`targets::visit`), allocation-free.
7. **Page and key map (session)**: the pages of a filled effect slot follow the sequencer pages in
   the ring; an empty slot is a blank page at the end, outside the ring. **Up/Down** walk colour >
   space > glue (filled or not); **`=` / `-`** swap the module of the current page's slot for
   the next / previous one that fits it (instrument, sequencer, modulator: among their kind;
   effects: through empty first), carrying params across by id and landing on the slot's
   first page. Temporary until the picker (M7). Flags: `--colour`, `--space`, `--glue`.
   `Session` builds the module itself (`Session::swap_slot`, `sample_rate` must be set) and the
   command goes through the same ring as any other, so replay stays a pure function of the log.
8. **Telemetry/snapshot**: `Shared.fx[3]`, `fx_params[3]`, `Snapshot.fx: [SeqSnapshot; 3]` (zeros while
   empty). The instrument's effective-param cell is read in full (16 words) so a swap to a module
   with a different param count needs no re-plumbing. `ui::Views` rebuilds a slot's view when
   the session's module id differs from the one it was built for.
9. **Delay time (open question 10, decided for now)**: one TIME param in beats with detents at
   15 musical divisions (±3.5 %), free between them, slewed 60 ms; no FINE, no FREE label.
10. **Effects harness (§9 "checkable")**: `output bypass latency params tail chunks determinism
    realtime cpu view`, see writing-modules.md section 9.

# Amendments from four-params (Ed's rule after M5)

Source: `plans/four-params.md`. **Every module has exactly one engine page of ≤4 params** (overrides §4's "≤ 3 engine pages").

Proposed wording for `docs/modules.md` (lead folds in):

- §Summary "Pages": replace "4 params per page, ≤3 engine pages per module (≤12 params)" by
  "**one engine page of at most 4 params** (the OP-1 rule: four knobs, no hidden screens)".
  Host pages follow unchanged.
- §4: "A module has ≤ 3 engine pages: more than 12 params is 'two modules'" becomes "A module
  has exactly one engine page of ≤ 4 params; more is a different module or a harder choice
  of what the four are. Extra settings belong to the host's layers (ENV, SETTINGS) or to the
  keys' modifiers."
- §3.3 / Challenge 5 ("Delay time can't be free or synced"): add the exception that is not
  an exception: a param may be *free and synced in one strip* if its mapping never changes:
  a plain-unit param with **tempo detents** (the module snaps near a division's value at the
  current tempo, and a snapped value follows tempo). The LFO's RATE is the example.
- Fit-test list: drop the sync/phase/colour/dirt pages (the fit test already does).
- `oqo_module::MAX_ENGINE_PAGES` is 1; `validate` says: "N params, but a module has one page
  of four params, like an OP-1 synth (four knobs, no hidden screens)...".
- LFO telemetry words: `DIV` (3, locked division + 1, or 0) and `HZ` (4, rate in effect) added;
  `HIST` moved from 3 to 5. SYNC param removed; indices are RATE 0, SHAPE 1, SKEW 2, PHASE 3.
- SAW params: CUTOFF 0, RES 1, ENV("SWEEP") 2, DETUNE 3. CHORD: TYPE 0, INV 1, VOICING 2, STRUM 3.

# Amendments from the UX pass (numbered pages, palm rejection, detent labels)

Source: `plans/ux.md`, `docs/palm-rejection.md`.

1. **Numbered pages (supersedes the ←/→ map of amendments M4/M6 and open question 3).** The number
   row is the page selector, one key per *slot*, never per loaded module: **1** shape sequencer,
   **2** play sequencer, **3** instrument, **4** ENV, **5** colour, **6** space, **7/8/9**
   modulators, **0** SONG, **shift+0** the master's glue. Shift+number is that page's shift layer
   while held (shift+4 SETTINGS, shift+7/8/9 ROUTING). An empty slot is a blank page naming what
   fits. A module with several pages (none have, since four-params) would step through them on a
   repeated press. For a module with no host envelope SETTINGS is an ordinary page on **4**.
   Pages are found by slot (`Session::number_pages`), so module authors change nothing.
   ←/→ stay as secondary ring stepping; Up/Down and shift+←/→ are removed.
2. **Modulation shortcut re-homed**: hold 7/8/9 + touch any strip aims modulator 1/2/3 there (was
   hold 1/2/3); the page turn waits for the key release and only happens if no touch used the key
   (a tap = go to the page; a filled-but-unused modulator gets its pages on first visit).
3. **`ParamDesc::detents` (contract change, additive)**: `Option<&'static Detents>` with
   `Detents { labels, beats: &[f64], capture: f32, domain: DetentDomain::{Beats, RateHz} }`,
   declared with `ParamDesc::...with_detents(&DETENTS)`. It is a *display and haptic hint*: the
   module's own DSP still does the locking, the table only has to agree with it (the delay's test
   checks it against `snap`). `RateHz` means the param is a rate and a detent is the rate at which
   one cycle lasts `beats` at the current tempo (the LFO's RATE); `Beats` is a length (delay
   TIME). `validate` requires a continuous param, one label per division, capture > 1. The strip
   shows the label ("1/4") instead of the number while the value is on a detent, draws a tick per
   detent, and the session counts a haptic click on catching one (same counter and `--haptics`
   flag as stepped params). **LFO**: add `.with_detents(&DETENTS)` to RATE once `lfo-tweaks` is
   merged, with `static DETENTS: Detents = Detents { labels: &DIVS, beats: &DIV_BEATS, capture:
   CAPTURE, domain: DetentDomain::RateHz }` (its `DIV_BEATS` is already `f64`); new detents then
   label themselves.
4. **Palm rejection** is a session filter on the touch frames (`oqo::palm`, `--palm`); the
   `Touch` boundary type is unchanged (its `major` axis is what separates palms from fingers).

# Amendments from M7 (the module picker)

Source: `plans/picker.md`. Supersedes `=` / `-` (M6 item 7).

1. **`ModuleDesc::about` (contract change, additive)**: `pub about: &'static str`, one line in
   plain words for the picker's card ("Two detuned saws through a filter you can sweep").
   `validate` refuses more than `MAX_ABOUT` (60) chars or a newline; a registry test refuses
   an empty or `TODO` text for any registered module. Scaffolds from `just new-module` start
   with a `TODO` that fails that test until filled in.
2. **`Command::Clear` also empties a modulator slot** (was effect and sequencer): the module
   comes back as `Reply::Retired`, its TARGET goes OFF, `retarget_mods` runs as for any other
   swap. A `Swap` into the emptied slot works as into any empty one.
3. **The picker** is a session state (`Session::slot_picker`), a pure function of the log:
   - *Open*: a slot's number key again while on its (last) page, including an empty slot's
     blank page; or a touch on an empty slot's blank page (that finger steers). Slots:
     1/2 sequencers, 3 instrument, 5 colour, 6 space, 7/8/9 modulators, shift+0 glue; ENV,
     SONG and SETTINGS have nothing to pick.
   - *Cards*: `slot_entries(slot)`: the registry filtered by kind (instrument: `Voiced`;
     effects by `EffectSlot`), EMPTY first except for the instrument. `picker::grid` lays
     them at most 4 across; `grid_hit` is the absolute pad hit-test (no dead zones).
   - *Audition*: a finger resting `DWELL_MS` (60) on a card loads it (`Command::Swap`, params
     carried **from the module that was there at open**, by id, so A > B > A loses nothing;
     putting the original back is bit-exact). The modulators' TARGETs are re-derived from the
     originals after every load (`remap_choice(original, now)`), then sent as `SetParam` after
     the `Swap` at the same sample, so hopping through a module without a param does not unplug
     the LFO. Loads of a slot are never closer than `SWAP_GAP_MS` (25 > `SWAP_FADE_MS` 20):
     the engine cuts a fade short when the next swap arrives (a click unless it finished), so
     the session never asks. A lift inside the gap keeps what was heard.
   - *Close*: lift keeps; Esc (does not toggle the trackpad while the picker is open) or the
     slot's key again restores the original; another number key restores and goes there.
     Other fingers do nothing while it is open; notes still play (that is how you audition).
   - What does not come back on cancel: the *instance state* (a delay's buffer, an LFO's phase)
     starts fresh, as in any swap (open question 9 stands); params and targets are exact.
4. **Modulator slots** get their pages (`mod_on`) as soon as a module is put in them, and lose
   them when emptied.
5. **Footer / screen**: the stage shows the header "5 COLOUR: pick an effect", "was X, hearing Y",
   a card per module (name, `about`, its four param names, `[was]` / `[hearing]`), the hovered
   card boxed; empty slots' blank pages say "press 5 again, or touch the pad".

# 12. Prior art and what was borrowed

- **OP-1** (`docs/inspiration/op-1.md`): four encoders/four params; nameless
  param names and a whimsical view per module; one modulation per instrument;
  the tombola. We borrow N = 4, one action, view-per-module, and make the
  limits structural (≤3 engine pages).
- **CLAP**: params have stable ids and flags `STEPPED`, `PERIODIC` (our
  *cyclic*), `MODULATABLE`; events carry sample offsets and note ids; modulation
  is separate from the base value, with per-note modulation addressed by note
  id (our future per-voice slot). We borrow all of those shapes.
- **nih-plug**: ranges with skew (our `Curve`), host-side `Smoother` on the
  param, normalised ↔ plain conversion, polyphonic modulation via voice id.
  Smoothing owned by the host is its lesson; we also hand modules a `Ramp`.
- **Mutable Instruments Plaits**: `Patch`/`Modulations` split (base vs
  modulation, with attenuverters that our host-side depth replaces),
  `trigger`/`level` gate semantics, fixed internal block size (24), engine
  with `out` + `aux`, no heap after init (a `BufferAllocator` at init: fits
  our init-vs-process rule exactly).
  **Marbles**: random generators with a *déjà-vu* loop: determinism from a seed
  is a feature (our per-track seed).
- **VCV Rack**: module = DSP `process` + a separate widget; params are one
  float with min/max/default and display unit; polyphonic cables. We borrow
  the DSP/view split; we reject per-sample `process` (CPU) and its JSON state
  blobs for v1 (open question 8).

# 13. Fit test

Eight modules are declared as real `ModuleDesc`s in
[`crates/oqo-module/tests/fit.rs`](../crates/oqo-module/tests/fit.rs) and
validated (≤7 char names, page rules, defaults in range, unique ids); chord
mode and the arp are also *implemented* against the `Sequencer` trait and run
as a chain over 2 s of blocks (balanced Offs, no dropped events, cycling
0,2,4 degrees). The other six are declarations plus the reasoning below.
Friction items are tagged **[F1…]** and collected in §14.

## 13.1 Gesture-lab synth ("SAW", host voices)
- **Params**: CUTOFF (cont, exp 90–13k Hz), RES (cont, exp, Q), ENV (cont,
  filter-env amount in octaves, *new*), DRIVE (cont, pow2, ×), DETUNE (cont,
  cents), VIBRATO (cont, pow2, cents). **Pages**: FILTER [CUTOFF RES ENV
  DRIVE], OSC [DETUNE VIBRATO]; then the host's ENV and SETTINGS. **Action**: none.
- **Telemetry**: voice count, effective cutoff and res (3 words) + per-voice
  amp via `ctx.index`. **View**: a magnitude curve of the filter in braille
  (cutoff/res are drawn from the params, so it moves with modulation), a dot
  per sounding voice at its pitch, size = envelope.
- **Friction**: [F8] vibrato LFO was shared across voices, now per-voice;
  [F9] the lab's single DECAY drove amp + filter sweep, now amp is the host
  ADSR and the sweep uses `ctx.env`, so *decay moves to page ENV* (question 5);
  smoothing (5 ms) and coefficient refresh (every 16 samples) become host
  smoothing and a per-sub-block refresh. Everything else maps 1:1. The existing
  `Engine` (sample-accurate split) becomes the host's sub-block splitter.

## 13.2 Plaits (one engine set, ported from MIT C++ or FFI)
- **Params**: HARM, TIMBRE, MORPH (cont 0–1), MODEL (stepped, 16 labels: the
  16 engines), DECAY and COLOUR (LPG, cont), TUNE (bipolar ±12 st), AUX (cont,
  main/aux mix). Plaits' three "attenuverters" (FM, TIMBRE MOD, MORPH MOD)
  are replaced by the host modulation depth. **Pages**: MACRO [HARM TIMBRE
  MORPH MODEL], LPG [DECAY COLOUR TUNE AUX]. SETTINGS only (no ENV page): glide,
  mode, bend. **Kind**: `Voiced`, `max_voices 1`, `EnvPolicy::Own`.
- **Telemetry**: model, trigger counter, 32-sample scope of the output.
  **View**: the engine's name as big letters, scope in braille, HARM/TIMBRE/MORPH
  as a moving point (like the module's front panel).
- **Friction**: [F1] MODEL has 16 choices (stepped; strip scrolls relatively);
  [F4] own envelope ⇒ `EnvPolicy::Own`, gate/velocity pass through as
  trigger/level; Plaits renders in 24-frame blocks, so chunk independence
  needs the adapter to carry a remainder (`process` is called with any 1..=64);
  it is monophonic so polyphony = 1 (can raise `max_voices` later at N× CPU);
  its aux output becomes an AUX mix param since our bus is just stereo; MODEL
  changes are internally glitchy: non-modulatable (stepped default).
  `trigger`'s three states (rising/high/unpatched) map to `VoiceStart.retrigger`
  and `ctx.gate`.

## 13.3 Drum kit (raw interface)
- **Kind**: `Raw{ KeyLayout::Pads{4,4} }`: 16 pads, key → pad index.
  **Params**: KIT (stepped: 808/909/lofi/acoustic), PITCH (bipolar ±12 st), DECAY
  (cont exp ×0.4–2.5), TONE (bipolar, filter), CRUSH, HUMAN (velocity/timing
  jitter, uses the seeded RNG). **Pages**: KIT [KIT PITCH DECAY TONE], DIRT [CRUSH
  HUMAN]. No ENV/SETTINGS page. **Action**: none (could be "roll").
- **Telemetry**: per-pad hit counter ×16 + per-pad level ×16 = 32 words.
  **View**: 4×4 pad grid in the same layout as the keys, a pad flashes on its
  counter change and decays by view time.
- **Friction**: [F2] the isomorphic grid repeats degrees (rows overlap), wrong
  for pads ⇒ `KeyLayout::Pads`. Sequenced into a kit, degree *is* the pad
  (`rem_euclid(16)`), scale-lock does not leave holes. The params are
  kit-wide: per-pad tuning would be a hidden "selected pad" mode, so rejected
  (a per-pad kit editor is a later module). Choke groups (closed hat chokes
  open) are internal. Raw `Off` is mostly ignored (one-shots); gate mode is the
  kit's own business. Samplers load assets in `create`; a sample set is chosen
  by a stepped param (KIT), so no state beyond params.

## 13.4 Arpeggiator (sequencer; implemented in `tests/fit.rs`)
- **Params**: RATE (stepped 1/4…1/32 incl. triplets), PATTERN (stepped: up, down,
  updn, converge, random, played), GATE (cont %), OCTS (stepped 1–4), SWING
  (bipolar), PROB (cont), ACCENT (cont). **Pages**: ARP [RATE PATTERN GATE OCTS],
  FEEL [SWING PROB ACCENT]. **Action**: LATCH (click toggles hold).
- **Telemetry**: step index, held count, latch state, step counter (event).
  **View**: held notes on a ring, the playhead dot steps round, latch lights an
  outline.
- **Friction**: [F14] the arp needs the transport (`beat`, tempo) and owns
  notes that outlive the sub-block, so it keeps a pending Off in its own state
  and emits it in the right later block (done in the test); with start-time
  policy "next step boundary on the global grid", never "when I pressed". LATCH
  needs Press only. Random uses the seed [F7]. When its input chord changes
  mid-step it just rebuilds the held set (no ids leak).

## 13.5 Chord mode (sequencer; implemented, chained into the arp)
- **Params**: SIZE (stepped dyad/triad/7th/9th), SUS (off/sus2/sus4), INV
  (root/1st/2nd/3rd), SPREAD (cont, open voicing), STRUM (cont ms, delay between
  notes). **Pages**: CHORD [SIZE SUS INV SPREAD], PLAY [STRUM]. **Action**: none.
- **Telemetry**: root degree, note count, up to 8 degrees, chord-name index.
  **View**: the circle-of-fifths / organ-stops idea from the OP-1 post, with
  the current chord lit; later also names a chord you played yourself.
- **Friction**: [F6] one key → N notes needs child ids and Off fan-in
  (`NoteId::child`, a 8-entry held table, done in the test); stacking in degree
  space is the big win (works in any scale incl. pentatonic) but `+2` degrees
  is not always a third there, so named chord qualities are only right in 7-note
  scales (view should say so); [F3] "modifiers add 7th/sus/inversion" needs the
  modifier state: `NoteOn.mods` carries ctrl/opt (Challenge 1); the strips set
  the persistent version, the modifier is a momentary override. Strum is a
  sample-offset trick (offsets up to 80 ms) and must therefore cross blocks like
  the arp (pending-event ring in module state).

## 13.6 Delay (effect, space slot)
- **Params**: TIME (stepped divisions 1/32 … 1 bar, dotted), FINE (bipolar ±50%
  of the time), FEEDBK (cont, ≤95%), MIX (cont), TONE (bipolar: dark↔bright in
  the loop), SPREAD (bipolar: ping-pong width). **Pages**: ECHO [TIME FINE FEEDBK
  MIX], COLOUR [TONE SPREAD]. **Action**: FREEZE (hold: input off, feedback 100%).
- **Telemetry**: time in ms, feedback, input level, 32-tap envelope of the delay
  line. **View**: echoes drawn as dots marching left→right, brightness decays
  with feedback, spacing = time.
- **Friction**: [F5] Ed's wishlist wants a beat-matched time. A single TIME
  param that is free *or* synced is "mapping depends on another param",
  banned, so: TIME (stepped, synced) + FINE (bipolar continuous), where
  modulating FINE gives tape-wobble. A fully free time (slap-back at 63 ms) is
  not a division, so a free-time delay is a *second module* or a TIME label
  "FREE" (a question); delay-line memory is sized at `create` for max time at
  the lowest tempo (a bar at 40 bpm = 6 s, ~2 MB stereo); a time change
  crossfades between two taps (module's business, no click). Tails across a swap
  are cut by the 20 ms crossfade (open question 9).

## 13.7 LFO (modulator)
- **Kind**: `Modulator{Bipolar, sidechain: false}`. **Params**: RATE (cont exp
  0.05–20 Hz), SHAPE (stepped: sin/tri/saw/sqr/rnd), SKEW (bipolar), PHASE
  (**cyclic**, 0–360°), SYNC (stepped: free, 4 bar … 1/8). **Pages**: WAVE [RATE
  SHAPE SKEW PHASE], SYNC [SYNC]. **Action**: RETRIG (phase reset on click).
- **Telemetry**: current value, phase. **View**: a scrolling trace of the
  value (the view keeps its own history ring: only the latest value is
  published), plus the target name from the host. Needs no extra DSP data.
- **Friction**: [F10] the cyclic PHASE param is the only natural cyclic
  param: it's relative on the strip; [F11] RATE and SYNC are the same
  "free vs synced" split as the delay: here SYNC is its own stepped param
  and RATE is ignored while SYNC ≠ FREE (this is *documentation*, not a
  dependency: RATE's mapping doesn't change, it just doesn't matter);
  key-sync needs the note events (so modulators receive them); output at 689 Hz
  control rate is fine to 20 Hz (S&H steps get a 1-block ramp from the host);
  because the LFO is a block-rate float, the shaper has to be evaluated at the
  end of the sub-block, and the phase continues across sub-blocks by `frames`.
  The envelope follower (the sidechain case) is the same trait with
  `sidechain: true` and no new concept; its source selector would be a stepped
  param with **dynamic labels** (track names), which the descriptor can't do:
  see open question 11.

## 13.8 Tombola (sequencer, free-running)
- **Params**: SPIN (bipolar, drum rotation speed/direction), GRAVITY (cont),
  BOUNCE (cont, restitution), BALLS (stepped 1–8), GRAVDIR (**cyclic**, gravity
  angle), GATE (cont exp, note length), QUANT (stepped off/1/16/1/8/1/4), HOLD
  (stepped off/on: keep the note pool after release). **Pages**: DRUM [SPIN
  GRAVITY BOUNCE BALLS], PHYS [GRAVDIR GATE QUANT HOLD]. **Action**: SHAKE (kick
  every ball with a random impulse).
- **Behaviour**: input notes (held keys, or a chord/arp upstream) are the pool;
  each ball is assigned a pool note; every wall hit emits On (velocity from
  impact speed) and a scheduled Off. No pool, no notes.
- **Telemetry**: drum angle, hit counter, last-hit wall, ball x,y ×8 = ~22
  words. **View**: a rotating circle in braille, balls as dots, a flash on the
  wall where the hit counter changed; positions are interpolated between
  telemetry frames on the view clock, which is the main reason the view has its
  own time.
- **Friction**: [F7] random and free-running: needs `InitCtx.seed` and the
  "no hidden randomness" rule so replays and renders match; it ignores its
  input events as triggers, only as pool changes (so the input slice is not
  "what to transform"); may emit many events per sub-block (capacity: 16 in
  the sink; extra hits are dropped and counted, a physical behaviour in a fast
  roll); QUANT delays a hit to the next grid tick (≤ 1/4 beat of latency) and
  therefore also holds pending events across blocks. [F10] GRAVDIR is cyclic.
  Physics time is wall time (samples), not tempo, unless QUANT is on.

# 14. Where the contract bent (and the fix)

| # | Friction | Found in | Resolution |
|---|---|---|---|
| F1 | Stepped with many choices doesn't fit an absolute strip | Plaits MODEL | Surface rule: stepped with n > 8 uses relative motion, one haptic click per step (this is where a click per step *is* the right feel). Descriptor unchanged. |
| F2 | Isomorphic grid duplicates notes: wrong for pads | Drum kit | `KeyLayout::Isomorphic \| Pads{cols,rows}` on instrument kinds; key → `degree = pad`. |
| F3 | Chord modifiers vs shift as the settings layer | Chord | `NoteOn.mods` (ctrl, opt). Challenge 1. |
| F4 | Engine with own envelope, fixed internal block | Plaits | `EnvPolicy::Own`; `process` takes any 1..=64 frames and carries its remainder; chunk-independence test with tolerance. |
| F5 | Time is "free or synced" | Delay | No inter-param dependencies; TIME + FINE decomposition. |
| F6 | One note → many, many → one | Chord → arp | `NoteId::child`, Off fan-in held-table in the module, host force-releases sounding ids on swap. |
| F7 | Randomness and free-running generation | Tombola, arp random, kit HUMAN | `InitCtx.seed`; no wall clock/hidden RNG; sequencer input need not be "transformed". |
| F8 | Cross-voice shared state | Lab synth | Not supported; per-voice instead. A shared `process` hook is deliberately not added. |
| F9 | The most-played param (decay) leaves the engine page | Lab synth | Accept; ENV is always the page after the engine pages. Question 5. |
| F10 | Cyclic has no ends | LFO PHASE, tombola GRAVDIR | Surface rule: cyclic uses relative motion. |
| F11 | Some params only matter when another is set | LFO RATE/SYNC | Allowed as documentation; mapping of one never depends on another. |
| F12 | Many voices write one telemetry struct | Lab synth, Plaits | `VoiceCtx.index`; host also publishes generic per-track telemetry. |
| F13 | Events across blocks | Arp, chord strum, tombola quant | Modules keep their own pending-event state (in the plain-data state); the sink is per sub-block only. |
| F14 | Sequencers need the clock | Arp, tombola, LFO sync | `ProcessCtx.transport` (`beat`, tempo, playing). |

Nothing needed a new *kind*; two things (F1, F10) are strip-surface rules
rather than contract changes; F2 and F3 are additions to the note path.

# Challenges

Points where the brainstorm's decisions look wrong or incomplete (nothing was
changed silently; the crate follows the recommendation in brackets):

1. **Shift cannot be both "settings layer" and a note modifier.** The roadmap
   uses shift for the technical-settings layer and also lists "modifiers (shift
   / ctrl / opt) add 7th / sus / inversion" for chord mode. Both are
   "shift held while the other hand is doing something". [Shift = settings page
   layer only; note modifiers are ctrl and opt; `Mods` has no shift.] Also
   unknown: whether modifiers count against the 6-key rollover limit
   (gesture-lab said they "may or may not arrive").
2. **"keys → sequencer → instrument" has one sequencer; the brief and the
   OP-1 post both chain chord → arp.** [2 fixed sequencer slots.] More than
   two is not needed by anything in the fit test.
3. **"Every instrument gets a host envelope page" isn't true for Plaits or
   drum kits** (own envelope / raw). [Only `Voiced` with `EnvPolicy::Host`
   gets ENV; the opt-outs get SETTINGS minus what doesn't apply.]
4. **"4 absolute strips" is not enough for cyclic and many-choice params**
   (F1, F10). Not a challenge to the decision, but an exception list; flagged
   because Ed said absolute strips surprised him and should know where relative
   motion sneaks back in.
5. **Grid interval in scale mode.** "Notes are scale degrees" holds up,
   but "row = a fourth apart" is 3 degrees only in a 7-note scale; in a
   pentatonic it is a different interval. [Keyboard layer decides; see
   question 7.]
6. **Roadmap says "N params"; the contract allows 12.** The "no hidden
   layers" rule is kept by calling the extra pages visible pages, but a
   module with 3 pages is already a fair amount to learn. [≤3 engine pages,
   most modules 1–2; harness warns above 8 params.]

# Assumptions made (copy in the track file)

See `plans/module-contract.md`.

# Open questions

**Decided:** Ed accepted every recommendation below (Phase 2 M0 review).
Kept in question form so the reasoning stays visible; ordered by how much
they change the design.

1. **Shift's role** (Challenge 1). Recommend: settings only. Ctrl/opt are
   note modifiers. Check rollover counts for modifiers.
2. **Sequencer slots per track**: 1 or 2? Recommend **2** (a "shape"
   sequencer like chord then a "play" sequencer like arp). Fixed, so the screen
   and mental model don't change.
3. **Page navigation keys.** Recommend ←/→ cycle pages, shift+←/→ reach the
   host pages (SETTINGS), number row stays tracks/presets. The MOD page via
   its own key (e.g. `M`) or hold to peek.
4. **Relative strips for cyclic and many-choice stepped params** (F1/F10).
   Recommend: yes. Absolute strips everywhere else. Haptic click per step for
   stepped only.
5. **Decay on the ENV page** (F9). Recommend: accept; keep ENV as the page
   directly after the engine pages. If it hurts in play, the answer is a module
   with its own decay param (like Plaits/kit), not a pinned strip.
6. **Pitch bend source.** `BEND` setting exists and `NoteMsg::Bend` is in the
   contract but nothing sends it: trackpad pressure was ruled out, the lid
   angle is a wildcard. Recommend: keep the message, don't wire it, revisit
   with a bender sequencer/modulator.
7. **Isomorphic grid interval in scale mode**: row up = +3 degrees (a fourth
   in a 7-note scale) vs a fixed number of degrees per octave fraction.
   Recommend +3 and leave pentatonic/odd scales to be judged by ear.
8. **Non-param module state** (step patterns for an Endless-style sequencer,
   chop points). Recommend: not in v1; add `Preset.state: Vec<u8>` / a
   `save_state` hook when the first module needs it (module state is plain data
   already, so it is an addition). Same question for the "store audio instead
   of motion lanes" thought: this contract is neutral, since motion lanes are
   just timestamped `SetParam`s; decide in Phase 3.
9. **Effect swap tails.** A 20 ms crossfade cuts a delay's tail. Recommend v1:
   cut. Later: keep the old effect running with muted input for its tail
   (≤2 s) and sum it, if Ed hears it as a click-free but abrupt change.
10. **Delay time: stepped divisions + FINE, no truly free time.** Recommend: yes
    for the first delay; a free-time slap/tape module can come later. Ed's call
    (taste).
11. **Dynamic labels** (an envelope follower's source selector lists track
    names). Recommend: defer to M5; either a host-built `SOURCE` param or the
    assignment gesture used for targets.
12. **Plaits route**: FFI over the MIT C++ (small, `cc` crate, fixed buffers
    at init) vs Rust port. Recommend FFI for the first port (fidelity,
    speed to ship), record/replay unaffected; a port later if hot reload needs
    pure Rust/WASM.
13. **Module hosting** (Phase 4). The contract is WASM-able (§11); nothing
    needed now.
14. **Tombola/arp quantisation default**: grid-locked to the transport (feels
    like a groovebox) vs free. Recommend grid-locked by default (QUANT = 1/16)
    for the tombola; Ed to judge by ear in a later try.
15. **Presets and the number row**: the roadmap uses 1–9 for tracks, presets
    and loop variations. Recommend: a module has ≤ 9 factory presets and the
    picker (M7) is where they are chosen; M0 only fixes their data shape.
