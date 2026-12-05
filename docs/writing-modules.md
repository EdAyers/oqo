# Writing an oqo module

Task-oriented. You know Rust, not oqo. The contract is
[`modules.md`](modules.md) (read §3 params and §6 voices if something here is
unclear); you do **not** need to read the engine.

Today **voiced instruments** (a `Voice`: one note's DSP, the host does
polyphony and the envelope), **sequencers** (notes in, notes out: chord
mode, arp; [section 7](#7-sequencers)), **modulators** (one control value
per cell: the LFO; [section 8](#8-modulators)) and **effects** (audio in, audio out: drive,
delay, glue; [section 9](#9-effects)) run in the host and the harness. Raw
instruments arrive later; their trait already exists in
`crates/oqo-module/src/module.rs`.

**Every module has exactly one engine page of at most 4 params** (Ed's rule): four strips,
no page turning to reach a sound. If you need more, it is two modules.

## The loop

```
just new-module pluck     # crates/oqo-mod-pluck, registered, compiles, plays a sine
just module pluck         # harness report: numbers, PNGs, a WAV to listen to
just run --module pluck   # play it (Z/A/Q rows = keys, trackpad strips = params)
just check                # the gate; runs the harness for every registered module
```

For a sequencer: `just new-module echo --kind sequencer`, then
`just run --shape echo` (or `--play echo`; `--shape chord --play arp` chains
two). Everything below is about instruments until section 7.

Names: lowercase letters/digits, 2-16 chars. The name is the module's id
(`ModuleDesc::id`) for `just module`, `--module` and saved projects.
`just run modules` (= `oqo modules`) lists what is registered.

## 1. What the scaffold gives you

`crates/oqo-mod-pluck/src/`:

| file | you write | notes |
|---|---|---|
| `desc.rs` | the declaration | params, pages, voice counts, telemetry names |
| `voice.rs` | the DSP | one `Voice`; state = plain fields |
| `view.rs` | the stage drawing | from params + telemetry + host voice table |
| `lib.rs` | almost nothing | `ENTRY`, `create` (builds the voices), `p::NAME` index constants |

## 2. Params and pages (`desc.rs`)

```rust
static PARAMS: [ParamDesc; 3] = [
    ParamDesc::continuous("cutoff", "CUTOFF", 90.0, 13000.0, Curve::Exp, Unit::Hz, 1400.0),
    ParamDesc::bipolar("fine", "FINE", 50.0, Curve::Linear, Unit::Cents),
    // also: ParamDesc::cyclic(id, name, period, unit)
    // stepped: ParamDesc::stepped(id, name, &[labels], default_index), e.g.
    ParamDesc::stepped("ratio", "RATIO", &["0.5", "1", "1.5", "2", "3", "4", "5", "7"], 1),
];
// labels are only strings: keep the numbers in one const next to them
pub const RATIOS: [f32; 8] = [0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 5.0, 7.0];
static PAGES: [PageDesc; 1] = [PageDesc { title: "SOUND", params: &[0, 1] }];
```

- **Stepped params:** the plain value is the choice index (0-based), and it
  jumps (no smoothing, and `ctx.params.index(p)` is already the new choice for the whole
  call that follows the change: use it only for slow decisions, such as which engine to
  run). DSP: `RATIOS[ctx.params.index(p::RATIO)]`. View:
  `ctx.params[p::RATIO]` is that index as an `f32`, so
  `RATIOS[(ctx.params[p::RATIO] as usize).min(RATIOS.len() - 1)]` (see
  `crates/oqo-mod-fm`). The strip shows the label; for a number in the DSP or
  view you index your own const table.
- `id` is forever (presets key on it); `name` ≤ 7 chars (a strip label); `about` is one
  line (≤ 60 chars, no newline) in plain words that the module picker shows on your card:
  what it sounds like or does, not how it works. A registered module with an empty or
  `TODO` about fails `cargo test -p oqo-modules`. A good `about` names the sound or what
  it does to the sound, in a musician's words: `"24 voices of a modular: pluck to drum"`,
  `"warm plate: a bright, dense wash"`, `"ping-pong echo locked to tempo"`. A bad one
  names the algorithm (`"Dattorro topology with allpass diffusers"`), repeats the name
  (`"A reverb"`) or promises (`"amazing"`).
- **Stepped labels** are the strip's value text: 1 to 10 chars (`validate` refuses an empty
  or longer one and names it; the strip has 22 cells beside three other strips). Aim for
  ≤ 7 like names (`DX BNK1`, `STRMACH`) and labels that read at a glance in capitals.
- **Defaults are plain units** (Hz, cents, index), not 0..1.
- Curves: `Linear`; `Exp` (equal travel = equal ratio: cutoff, rate; needs
  `min > 0`); `Pow(k)` (resolution at the low end: drive, depth).
- **One page of at most four params** (the OP-1 rule: a synth has four knobs, no
  hidden screens); `validate` refuses a fifth param or a second page, and says why.
  Strip 1..4 = left to right. Host pages (ENV, SETTINGS, ROUTING, SONG) don't count.
  See [Choosing your four](#choosing-your-four).
- **A param's mapping never depends on another param**: its range, curve, labels
  and units are fixed (the host records, modulates and draws it without asking
  you). What it *does to the sound* may depend on another param, as on the
  OP-1 and Plaits (TIMBRE means something different per MODEL); Ed is fine
  with that, and later views should make the link visible. Prefer it to be one
  idea per strip anyway (see Choosing your four).
- Keep `p::NAME` in `lib.rs` equal to the index in `PARAMS`.
- You do not write ENV (attack/decay/sustain/release) or voice settings: the
  host adds an ENV page after yours and multiplies each voice by its envelope.
  (Opt out with `EnvPolicy::Own`: then your voice must return
  `VoiceStatus::Done` when silent.)
- `ModuleDesc::validate()` checks all of the above (the harness runs it).

### Choosing your four

Four strips are a small space, so spend them on the *largest, most interesting* space the
module has. In order:

1. **List everything you would like to expose, then cut.** Ask of each: does moving it
   across its whole travel change the sound in a way you would *play*? A param that only
   matters in a corner (a second filter's tilt, a 5 Hz vibrato at 0) goes first.
2. **No dead zones.** Every part of a strip should do something audible. If half the
   travel is inaudible, narrow the range or fold the param.
3. **Fix what is not worth a strip.** A constant chosen well (the saw's drive) beats a
   strip nobody touches; say in `desc.rs` that it is fixed and why.
4. **Fold two related things into one strip** only when it is *one mapping*: one param
   that is musically one idea (the chord's TYPE lists DYAD ... 9TH and SUS2/SUS4 on one
   stepped strip; the LFO's RATE is Hz with tempo detents). Avoid "if mode is x then this
   strip means y" when a split would do; when the module's nature is modes (Plaits'
   MODEL), it's allowed, but the strip's range and labels still never change.
5. **Modifiers and the host already own some jobs**: ctrl/opt on a key (chord's 7th and
   sus4), ENV and SETTINGS (attack, release, voices, glide), the action click (RETRIG,
   LATCH). Do not spend a strip on what one of those covers.
6. **Put a twist on the knob.** An OP-1 param is rarely the plain knob of a rack
   synth; it is that knob with an idea in it. Ed's favourite: on the OP-1's DR WAVE
   engine one param is *cyclic*: it sweeps the waveform, which loops several times over
   the strip, and the bit rate at the same time, at a different rate. One strip, two
   effective params, and modulating it sounds fresh because the two move out of step.
   Ask: what single gesture would make this strip surprising?
7. Check it on the PNGs and `demo.wav`: sweep each strip and ask whether you would miss
   it.

Always four (Ed, after M5): it matches the OP-1 and it forces you to be careful and
creative about what each param does. (A shift page of four more may be allowed later "if
desperate"; not supported today.)

## 3. The DSP (`voice.rs`)

```rust
fn process(&mut self, ctx: &VoiceCtx, out: &mut Stereo, tel: &mut Telemetry) -> VoiceStatus
```

- Called once per **sub-block of 1..=64 frames** (`ctx.frames`: any length, not
  always 64). Loop `for i in 0..ctx.frames`; never assume 64. The host cuts
  sub-blocks at note times, so the cut points move: your output must not
  depend on them (the `chunks` check).
- **Add** to `out.l[i]` / `out.r[i]` (the host sums voices). Mono: write both.
- `VoiceCtx` fields (`n = ctx.frames`):

  | field | type | meaning |
  |---|---|---|
  | `index` | `usize` | which voice this is; your telemetry slice is `base + index` |
  | `frames` | `usize` | frames in this call (1..=64) |
  | `sample_rate` | `f32` | Hz |
  | `params` | `&ParamBlock` | `get(i)` end value; `ramp(i)` a `Ramp`; `index(i)` stepped choice (`usize`) |
  | `pitch` | `Ramp` | fractional MIDI note, glide + bend included; **linear in semitones** over the call: read `pitch.at(i, n)` per frame (see below) |
  | `gate` | `bool` | key held (false once released) |
  | `env` | `EnvBlock` | host envelope 0..1, `env.at(i, n)` per frame; `from`/`to` at the ends. Always 1 under `Own` |
  | `velocity` | `f32` | 0..1 |

  `Ramp { from, to }` is a value over the call; **`ramp.at(i, n)` is its value
  at the *end* of frame `i`** (`from + (to - from) * (i + 1) / n`, so `at(n - 1, n) == to`;
  the next call's `from` is that value, so calls join without a repeated sample). Use it for
  anything audible instead of your own lerp. **Read it at the frame you are rendering and
  never look ahead inside a call** (`pitch.at(min(i + 12, n - 1), n)` to get "the middle
  of my 24-frame block" is exactly the `chunks`/`modes` failure, reported as a difference
  when the host cuts the call elsewhere: the value you read depends on `n`). For
  params and `env` it is identical however the host cuts the blocks
  (bit-exact; `pitch` is constant unless a bend moves it), so a filter sweep or FM index driven by `ctx.env.at(i, n)` is
  fine; the host multiplies your output by the same envelope afterwards.
  `get`/`.to`/`.from` read once per call are *not* split-independent: do not
  drive anything audible from them (use them for slow decisions only). Param
  values are smoothed and include modulation; a param change lands within
  64 frames. Note-ons land on their exact frame.
- **Pitch and glide:** the host does poly/mono/legato/glide for you. While a
  glide runs, `ctx.pitch` moves within the call, so compute your frequency
  per frame, `midi_hz(ctx.pitch.at(i, n))` (the saw does the `exp2` per sample
  only while `pitch.from != pitch.to`); never `from`/`to` once per call, or Hz
  interpolated between them: the harness `modes` check fails that ("changes
  by x% of peak when the host splits sub-blocks"). Legato notes and glides
  never call `start`: keep your phases continuous when the pitch changes.
- `ctx.gate`, `ctx.velocity` as above.
- `start(&mut self, note, ctx)`: a note begins on this voice. Reset phases here:
  the host fades a stolen voice out (3 ms) before calling it, so a reset never
  clicks. It is not called for a legato continuation.
- `reset()`: forget everything (called when the voice is freed).
- Per-voice state only. Voices share nothing (the host gives each its own
  struct; telemetry is the one shared thing: write only your slice). Telemetry keeps only the *latest* value of a word, shared by
  all voices, so it cannot carry a signal picture (a scope) of a polyphonic instrument:
  let the view keep its own history ring (filled from `ctx.time` and the words that say
  what to draw) and draw from that.
- **Real-time rules in `process`/`start`/`reset`:** no allocation or freeing
  (`Vec::new/push`, `Box::new`, `format!`, `.clone()` of a Vec, dropping a Vec),
  no locks, no I/O, no logging, no panics (indexing out of range, unwrap).
  Allocate in `create` / `Voice::new`.
- Randomness: derive from `InitCtx.seed` (passed to `create`), never a clock.
- Cost: refresh expensive coefficients every N samples (the saw does it every
  16), no `powf`/`exp`/`sin` per sample if a recurrence works.
- Gain: the host multiplies the sum of voices by 0.352 and soft-clips at 1.0.
  The harness wants a default-params peak between 0.02 and 0.95 over a single
  note, a chord and more notes than voices; the template's 0.3 per voice is a
  safe start.

## 4. Telemetry and the view (`view.rs`)

The DSP half publishes up to 64 `f32` words (`tel.words[i] = ...`, latest value
wins; counters wrap at 2^24, compare with `!=`). Name them in `DESC.telemetry`
(documentation). Voices share one `Telemetry`, so per-voice words go at
`base + ctx.index`. Words go stale when a voice ends: use
`ctx.host.voices[i].active` to decide which per-voice words to trust.

The view draws the stage (92×9 cells) from `ViewCtx`: `params` (effective plain
values, `ctx.params[p::X]`), `telemetry` (your words:
`ctx.telemetry.words[TEL_VOICE0 + i]` is a plain `f32` array; the template view
reads one per voice), `host` (voice table: `active`, `pitch`,
`env`, `released`; meters; beat), `time`/`dt` (the view's own clock: animate
freely). Canvas: `size()` in cells, `text(col, row, s, level)`, and braille
`dot(x, y, level)` with 2×4 dots per cell (so the stage is 184×36 dots).
Levels are brightness 0..1. The view must survive any canvas size and never
touch audio. Ideas: draw what the sound *is* (filter curve, waveform, the
voices as dots at their pitch), not a meter.

## 5. What the harness checks (`just module <id>`)

Automatic for every registered module, in `just check`. Failures print what
happened with numbers, then what to do.

| check | fails when | typical fix |
|---|---|---|
| `descriptor` | `validate()` fails; default doesn't map back; wrong voice count | read the message |
| `output` | NaN/inf/denormals at default, all-min or all-max params, **and at every choice of every stepped param** (one at a time, the rest at default: each must be finite, audible, clear of the clip); silent (< 0.02 peak); clipping (> 0.95 peak) or rms > 0.5 | clamp inputs (cutoff < Nyquist), lower gain |
| `params` | sweeping a param across its range (two notes) changes none of: level ≥ 1 dB, brightness ≥ 8%, attack brightness, envelope shape ≥ 1.5 dB, beating, pitch ≥ 0.6%, pitch wander ≥ 12 c, stereo width | wire the param into `process`, widen its range |
| `realtime` | any allocation or free during process/start/reset, at defaults, all-min/max and on every stepped choice (the message says which) | preallocate in `create` |
| `chunks` | output differs > 0.01% of peak (-80 dB; the saw and fm differ by exactly 0) when the host cuts `process` calls at other places (every 61 frames, every frame near notes, fibonacci). The message names the note event nearest the first difference | advance state by `ctx.frames`, not per call; use `.at(i, n)`, not `.to`, for audible values; no per-call LFO steps |
| `release` | voices still active 2.5 s after note-off, or sound after they are freed | return `Done` (Own policy), clear state in `reset` |
| `modes` | in any of 7 voice-mode scenarios (poly, poly+glide, mono, legato, mono+glide, legato+glide, 2 voices with steals): NaN, a voice still active 2.6 s after the last note-off, a **click** (a sample-to-sample jump > 2x the settled sound's, in the first ms after the host moves a sounding voice) or output that changes > 0.01% of peak when sub-blocks are split | derive pitch from `ctx.pitch.at(i, n)` per frame; keep phases continuous; return `Done` |
| `cpu` | > 3% of a core per voice at 48 kHz, at defaults or on any stepped choice (the report names the dearest) | cheaper inner loop |
| `view` | panics at any canvas size, draws nothing, (warn) looks the same idle/one note/chord | see the message |

It also writes, to `scratch/modules/<id>/`, the real app screen as 1280×720
PNGs (**open them with the image reader and look**: layout and "does it move"
problems only show there). The report prints what each one shows; all four
are the app UI after a short offline render:

| file | state |
|---|---|
| `view-idle.png` | no notes, params at defaults |
| `view-one-note.png` | one voice held 0.45 s (degree 3), defaults: your per-voice drawing with one voice |
| `view-chord-params-high.png` | five voices held, every param at 0.8 |
| `view-chord-released.png` | the chord 0.15 s after note-off: voices in release (`released`, env falling) |

The footer's `fingers 0` and dim key grid are the app's trackpad/keyboard
input, which the harness does not simulate: voices are still sounding (look at
the stage). The hud line names the state. And `demo.wav` (a phrase, a chord,
then a sweep of each param in turn: for Ed to listen to; the harness cannot
judge sound quality).

A passing harness means "safe and every knob does something", not "good". Play
it (`just run --module <id>`) or hand Ed a `just run --module <id>` line and a
checklist.

## 6. Doing it end to end

1. `just new-module <name>`; read the three small files.
2. Edit `desc.rs` (params, pages), keep `p::` in step.
3. Write the voice; `just module <name>` after each step. Fix by the messages.
4. Make the view show something true about the sound; look at the PNGs.
5. Try presets/defaults: pick defaults that sound good on a held chord.
6. `just check`; commit `feat(mod-<name>): ...` (scope `mod-<name>`, as AGENTS.md).
7. Notes for Ed: a `just run --module <name>` line and 3-5 things to judge.

## 7. Sequencers

A sequencer sits between the keys and the instrument: `keys > shape > play >
instrument`. Two fixed slots per track, each empty (pass-through) or one module;
`--shape <id>` / `--play <id>` fill them for now (the picker is M7). Chord mode
(`crates/oqo-mod-chord`, a transformer that holds notes across blocks) and the
arp (`crates/oqo-mod-arp`, steps on the clock) are the two reference modules;
`crates/oqo-mod-template-seq` is the scaffold. Read `seq.rs` of both before writing
a third: together they use every part of the trait.

```rust
fn process(&mut self, ctx: &ProcessCtx, params: &ParamBlock, notes: &[NoteEvent],
           actions: &[ActionEvent], out: &mut EventSink, tel: &mut Telemetry)
fn reset(&mut self)
```

**Files** (`just new-module x --kind sequencer`): `desc.rs` (params, pages, optional
action, telemetry names; `Kind::Sequencer`), `seq.rs` (the `Sequencer`, and the
`View` in the template), `lib.rs` (`ENTRY`, `create`, `p::NAME` indices).
Params, pages, strips and the view work exactly as in sections 2 and 4; the host
page order for a track is: instrument pages, ENV, shape pages, play pages, and SONG
(tempo, key, scale). Pages are reached by number keys, one per slot (1 shape, 2 play, 3
instrument, 4 ENV, 5 colour, 6 space, 7/8/9 modulators, 0 SONG, shift+0 glue).

### What `process` gets

- `ctx.frames` (1..=64: any length, and the host cuts blocks at every command, so the
  cut points move), `ctx.sample_rate`, `ctx.scale` (the global `Scale`;
  `ctx.scale.len()` = degrees per octave: 7 in C minor, 5 in a pentatonic).
- `ctx.transport`: `sample_pos` (absolute sample of frame 0), `beat` (quarter notes at
  frame 0), `tempo_bpm`, `frames_per_beat(sr)`, and
  `frame_of_beat(beat, sr)` = the (fractional) frame at which the clock reaches that beat.
  The clock is one master: exact whatever the callback size, and re-anchored on tempo
  changes, so a step list stays on the grid through a tempo change. Never keep your own tempo.
- `notes`: the events that reached this slot in this sub-block, in time order
  (from the keys, or from the previous slot). `NoteEvent { offset, msg }`, `offset` in
  `0..frames`. `NoteMsg::On { id, degree, chroma, velocity, mods }` / `Off { id }` /
  `Bend`. `mods` has ctrl/opt (never shift: that is the settings layer): chord mode reads
  them as a momentary 7th (ctrl) and sus4 (opt). Degrees are relative to the scale root:
  `degree + 2` is "a third up" in any 7-note scale, and the host resolves pitch later.
- `actions`: the click (Space for now): `Press` and `Release`. A `Release` you never saw
  a `Press` for must be ignored (the harness sends such releases to move block cuts).
- `params`: plain values (stepped = index), smoothed by the host; they land within
  64 frames. Read slow settings (a stepped pattern, a gate length) once per call.
- `out: &mut EventSink`: fixed capacity (64 events per sub-block). `out.push(event)`
  returns false and counts a drop when full (the harness fails a module that drops).
  Events may go out in any order; the host sorts them by offset (stable) before the next
  slot or the instrument, so an `Off` pushed before an `On` at one offset stays first.
- `tel`: up to 64 `f32` words, latest wins; counters wrap at 2^24 (compare with `!=`).

### The rules a sequencer lives by

1. **Every `On` you send gets exactly one `Off` with the same id**, including when its
   input `Off` arrives, when your gate ends, when a strum is cut short (a note that never
   started needs no `Off`: cancel it), and when the slot's input stops. Ids: `id.child(i)`
   (i < 16) for notes derived from an input note (a chord's 3 notes, a harmony), or a
   counter in your own id space (`(1 << 40) | n`) for notes you generate. Never reuse a live id.
2. **Time comes from the transport, not from counting.** A grid-locked step is at
   `f = ceil(ctx.transport.frame_of_beat(k * len, sr) - 1e-6)` for every `k` whose `f`
   falls in `0..frames` (the epsilon keeps a step that lands exactly on a sample from
   flipping when blocks are cut elsewhere). An event later than this block (a gate end, a
   strummed note) is kept in your own state as an *absolute sample* and emitted in the block
   that contains it, with `offset = due - ctx.transport.sample_pos`.
3. **Interleave inputs and steps in time order.** A key at offset 30 must not change a
   step at offset 10 of the same block: walk the steps, and before each one apply the input
   events with `offset <= f` (the arp does this; `ArpSeq::process`). Otherwise the notes depend
   on where the host cut the block and `chunks` fails.
4. **No allocation, locks, logging, clock or global state in `process`/`reset`.** Fixed-size
   arrays in the struct (chord: 16 held keys, 32 pending strum notes), allocate in `create`.
   Insertion-sort in place instead of `Vec::sort`.
5. **Randomness from the seed**: `InitCtx.seed` is per track (and per slot); keep an RNG in
   your struct, draw once per *musical* event (a step), never per call.
6. **Free-running generators** (the tombola) ignore `notes` except as a pool. They still
   emit on the clock if QUANT (default 1/16) is on; physics runs in samples
   (`ctx.frames` per call), never per call. The harness' `grid` check fails notes that are
   neither near a key-down nor on the beat grid *at default params*, which is why the
   quantised default matters; other params that free the clock only warn.
7. Held-note tables are bounded: when full, ignore the extra key (an `On` you never sent
   needs no `Off`), never grow a Vec.

### Writing the tombola from this

`SPIN GRAVITY BOUNCE BALLS | GRAVDIR GATE QUANT HOLD`, action SHAKE (modules.md §13.8):
the pool is the set of held input notes (add on `On`, drop on `Off`, or keep with HOLD);
each ball is a point in a rotating drum integrated over `ctx.frames / sample_rate` seconds
per call from `ctx.params` (cyclic GRAVDIR: `params.get(p::GRAVDIR)` degrees), a wall hit
becomes `On` (velocity = impact speed, degree = the ball's pool note, `id = (1<<40)|hits`)
and a pending `Off` `gate` later. With QUANT on, a hit waits in a pending ring until the next
`ceil(frame_of_beat(k * len) - 1e-6)` point (so it is on the grid and the
`chunks`/`grid` checks hold). SHAKE (`Press` only) kicks every ball with a seeded impulse. Telemetry
words: drum angle, a hit counter, ball x/y (view interpolates on `ctx.time`).

### What the harness checks for a sequencer (`just module <id>`)

The module runs in slot 0 (and slot 1) of the real host in front of a silent stand-in
instrument (and the saw for audio checks), with six scripted scenarios: a held key, a chord,
rapid taps, ctrl/opt keys, action clicks, and a tempo change (120 > 150 > 97 BPM)
while a key is held. The notes that reach the instrument are read from the engine's tap.

| check | fails when | typical fix |
|---|---|---|
| `descriptor` | `validate()` fails (names > 7 chars, ...) | read the message |
| `balanced` | an `On` with no `Off` (stuck), an `Off` for a note never started, an id started twice, notes still starting 2 s after the last key/click, > 64 events in a block (dropped), no notes at all. Runs at default, all params 0 / 1 / 0.5, slots 0 and 1 | rule 1; cancel pending notes on `Off` |
| `grid` | at default params, a note starts neither within 150 ms of a key-down (a strum) nor on the beat grid (1/1 to 1/16 of a beat and triplets, within 1.5 samples) through the tempo change. Off-grid at other param values is a warning | rule 2; fire from `frame_of_beat` |
| `params` | a param changes no note (time, pitch, velocity, id) at any value in any scenario | wire it in, or make the scenario reach it |
| `chunks` | the notes differ in time or content when the callback is 1 / 333 / 4096 / 64 / 1000 frames or the host is forced to split sub-blocks every 97 or 331 frames | rules 2 and 3 |
| `determinism` | two fresh instances with the same seed and input play different notes | rule 5; no statics |
| `realtime` | any allocation or free during `process`/`reset` | rule 4 |
| `cpu` | more than 1% of a core on top of the instrument | look for quadratic loops |
| `view` | panics at a canvas size, draws nothing, or looks identical idle and playing | as for instruments |

Artifacts in `scratch/modules/<id>/`: `view-silent.png`, `view-playing.png`,
`view-params-high.png`, `view-released.png` (the real app screen with your module's page,
the saw after it, headless; open them), and `demo.wav` (chord, taps, modifiers through the
saw at defaults, then every param at 0.7: for Ed's ears).

For replay: `oqo synth x.jsonl --seq` writes the chord > arp session, and
`oqo replay x.jsonl --shape chord --play arp --wav out.wav --png-dir frames` plays it
headless; `Replay.tap` (see `crates/oqo/tests/sequencers.rs`) is every note the instrument got,
with its sample, for asserting that notes land on the beat.

## 8. Modulators

A modulator makes a control signal: an LFO, a random walk, later an envelope or an
audio follower. The track has three slots; a filled slot sleeps (it is not even run)
until something is aimed at it. `crates/oqo-mod-lfo` is the reference (one RATE strip: Hz with tempo detents,
seeded random shapes, a view drawn from telemetry only); `crates/oqo-mod-template-mod`
is the scaffold.

```
just new-module wobl --kind modulator    # crates/oqo-mod-wobl, registered, a free-running wobble
just module wobl                         # harness: numbers, PNGs, demo.wav
just run --mod1 wobl                     # play it: hold 7, touch a strip (aims modulator 1 there)
```

```rust
fn process(&mut self, ctx: &ProcessCtx, params: &ParamBlock, notes: &[NoteEvent],
           sidechain: Option<&Stereo>, actions: &[ActionEvent], tel: &mut Telemetry) -> f32
```

**What you write** (`just new-module x --kind modulator`): `desc.rs` (params, pages, the
RETRIG-style action, `Kind::Modulator{polarity, sidechain}`), `modulator.rs` (the
`Modulator` and its `View`), `lib.rs` (`ENTRY`, `create`, `p::NAME`). Params, pages, strips
and views work as in sections 2 and 4, with two differences: **you own all four strips**
of your pages (there is no ENV page), and **you do not write ROUTING**. Where the signal
goes (TARGET) and how far (DEPTH, bipolar) are the host's two params on the shift layer of
your pages (`mod1.target`, `mod1.depth`, ...: ordinary host params, so they are
recordable). You never know what you modulate.

### How the host calls you

- **Once per 64-frame cell, on the global grid** (`ctx.frames == 64` from the engine; any
  1..=64 is legal and the harness tries them). The returned value holds for the next
  cell, and the target param ramps to it, so there is no zipper noise and no need to
  smooth. So the control rate is ~690 Hz: an LFO is clean to ~20 Hz, no audio-rate.
- **Polarity:** bipolar `-1..1` or unipolar `0..1`. The host adds `depth × value` to the
  target's *normalised* base (depth 1.0 = the whole strip), then clamps (cyclic params
  wrap), so an exponential cutoff is modulated in octaves. Out-of-range values are
  clamped by the host, and the harness fails you for them anyway.
- **Time:** `ctx.transport.beat` is the beat at the start of this call (exact, whatever
  the callback size). A tempo-locked LFO is a function of it:
  `phase = (beat + frames / frames_per_beat) / cycle_beats` plus an anchor you reset on
  RETRIG; a free one advances `phase += rate * frames / sr`. Advance by `ctx.frames`, never
  once per call (the `chunks` check). Keep phases in `f64` and **never let a phase that
  is just below a cycle round up to exactly 1.0 in `f32`** (it reads as the start of the
  next cycle: the LFO had exactly this bug).
- **Rate that is free *and* tempo-synced in one strip** (the LFO's RATE): a log Hz param
  whose value near a division's rate at the current tempo (within 8%; nine divisions, 1BAR to 1/16T incl. 3/4 and 1/3 bar) *is* that division.
  The module keeps `lock: Option<(division, rate_when_locked)>`: while the param is
  untouched (within 0.4%) the lock holds, so a snapped rate follows tempo changes; when
  it moves the lock is decided again. The mapping of the param never changes; only the
  module's behaviour near a detent does. Publish the lock in telemetry for the view.
  When the lock changes, **do not let the phase jump**: keep the old phase going and decay
  the gap to the beat-locked one exponentially (the LFO: tau 60 ms, a function of
  `ctx.frames`, so block cuts don't matter) until it lands exactly on the beat.
  **Declare the detents** on the param (`.with_detents(&DETENTS)`, `oqo_module::Detents`: the
  division labels, their lengths in beats, the capture ratio, and whether the value is a
  length in beats or a rate in Hz) so the strip says "1/4" when the value is on one, draws a
  tick for each and clicks the trackpad (`--haptics`) as one is caught. Build the module's own
  snap from the same tables, so a new detent appears everywhere at once.
- `actions`: the click while your page is shown (Space for now): `Press`/`Release`;
  ignore a `Release` you never saw a `Press` for. Delivered with the next cell.
- `notes` is empty and `sidechain` is `None` for now (key-sync and the audio follower are
  later); take them as `_`.
- **Randomness** comes from `InitCtx.seed` (per track *and* slot), drawn once per
  musical event (a cycle), never per call. Publish the last few draws in telemetry if the
  view needs them (the LFO publishes 8), so the picture is a pure function of
  params + telemetry + tempo and replays/PNGs are deterministic.
- **Telemetry** as usual (latest wins, counters wrap). The host also publishes your
  returned value; the view of a modulator page draws *under* a header line the host owns
  (where you are aimed, how far), so the stage you get is one row shorter.

### What can be aimed at what

The target table of a track is, in signal order: the shape and play sequencers' modulatable
params, the instrument's, the host ENV (A D S R) and GLIDE, then the params of the
**lower-numbered** modulators (so modulator 2 can wobble modulator 1's RATE; 1 cannot aim
at 2 or itself: no cycles by construction, and the engine evaluates slot 3 first). Stepped
params are never targets. `oqo_engine::targets::targets` builds the table; the engine, the
session (shortcut, picker) and the screen all use it.

### What the harness checks for a modulator (`just module <id>`)

| check | fails when | typical fix |
|---|---|---|
| `descriptor` | `validate()` fails | read the message |
| `range` | a value (or a telemetry word) is NaN/inf or outside the polarity's range, at default, all-0/1/0.5, every choice of every stepped param, 40/120/240 BPM and a tempo change, with clicks | clamp; check log/division |
| `moves` | at defaults the value spans less than 0.1 in 4 s | make the defaults move |
| `params` | a param changes the output in none of the contexts (default, or one stepped choice at a time): a param that only matters in one mode of another is alive in that context, so that is fine | wire it in |
| `chunks` | the end-of-cell value changes by > 1e-3 when a cell is cut as 64×1, 37+27, 7+57, 32+32, 63+1 (a few cells may differ: a cycle boundary exactly on a cell end) | advance by `ctx.frames`; use `ctx.transport.beat` |
| `determinism` | two fresh instances with the same seed differ | seed an RNG from `InitCtx.seed`; no statics |
| `realtime` | any allocation or free in the engine with the module aimed at the saw, params moved and clicks mid-run | fixed arrays, allocate in `create` |
| `cpu` | more than 0.5% of a core | it runs once per 64 frames: nothing heavy |
| `view` | panics at a size, passes NaN levels, draws nothing under the header, (warn) looks the same 0.3 s apart while running | draw from telemetry |

`scratch/modules/<id>/`: `view-mod-page-a.png` / `view-mod-page-b.png` (the real app, the
modulator's page 0.3 s apart), `view-mod-routing.png` (shift held: ROUTING with the live
value), and `demo.wav` (a chord through the saw with you on its cutoff, then every param
at 0.8 in turn). Open the PNGs. `tests/broken_mod.rs` shows each check biting.

For replay: `oqo synth x.jsonl --mod` writes the wobble-bass session and
`oqo replay x.jsonl --wav out.wav --png-dir frames` plays it with the default modulators
(`lfo` in all three slots; `--mod1 <id>`, `--mod2`, `--mod3` choose, `--no-mod` empties them).

## 9. Effects

An effect is audio in, audio out, in place: `Effect::process(ctx, params, actions, io, tel)`
on a stereo planar `Stereo{l, r}` (an instrument that is mono has already been spread to
both sides by the host). It sits in one of three slots, declared in its descriptor with
`Kind::Effect{slot}` and `EffectSlot`:

| slot | where | for |
|---|---|---|
| `Colour` | per track, right after the instrument | drive, filter, chorus: change the tone |
| `Space` | per track, after colour | delay, reverb: the room, usually with a tail |
| `Glue` | the master, after the master gain, before the soft clip | a bus compressor or limiter |

An empty slot is a bypass (bit-identical to a build without effects). `oqo-mod-drive`
(colour: three curves, a tilt, a mix), `oqo-mod-delay` (space: ping-pong echo locked to the
tempo) and `oqo-mod-glue` (master compressor) are the references; `oqo-mod-template-fx` is the
scaffold.

```
just new-module fizz --kind effect --slot colour   # crates/oqo-mod-fizz, registered; a lowpass in the colour slot
                                        # --slot is required (colour | space | glue): it is part of what an effect is
just module fizz                        # harness: numbers, PNGs, demo.wav
just run --colour fizz                  # play it (--space / --glue for those slots)
                                        # in the app: 5 / 6 / shift+0 go to a slot's page, press the key again to open the module picker
```

**What you write:** `desc.rs` (params in one page of up to 4, `Kind::Effect{slot}`,
telemetry names), `fx.rs` (the `Effect` and its `View`), `lib.rs` (`ENTRY`, `create`,
`p::NAME`). Params, pages, strips and views work as in sections 2 and 4. Effect params are
host-smoothed and can be a **modulator's target** (they appear in the 2D picker map and the
LFO can aim at the delay's FEEDBK); stepped params cannot.

### How the host calls you

- Per sub-block of 1..=64 frames, in place. **Process per sample** and read params per frame
  with `params.ramp(i).at(k, n)`: that is the host's line over the cell, identical however
  it cuts blocks. `get(i)` (the end value) used for anything audible, a coefficient
  computed once per call, state advanced per call: all depend on the cuts and fail
  `chunks`, which compares to 1e-6 under 5 different cuts *with the params sweeping*.
- **Dry/wet:** name it `mix` with 0 = dry and write `dry + (wet - dry) * mix` (or
  `dry + wet * mix` for an echo that stays added to the dry); the harness checks that
  MIX 0 gives the input back exactly. No gain or filter on the dry path.
- **Latency is 0.** No lookahead, no block delay: the host does not compensate. A delay's
  echo is later by design; the dry signal and the first sample of any wet path are not.
- **Tempo:** `ctx.transport.tempo_bpm` is constant within a call. The delay locks TIME to
  the beat with *detents*: one continuous TIME param in beats (an exponential strip,
  1/32 note to a bar) that snaps to the musical divisions within 3.5 % and is free
  between (still in beats, so it follows the tempo). That is one param with no mode and
  nothing mapped by another param (the contract rule), instead of FREE/SYNC. The time is
  slewed (60 ms) so changes bend like tape instead of clicking.
- **Tails and `silent()`:** an effect keeps processing after the notes stop. Override
  `Effect::silent(&self) -> bool` to say when it holds nothing audible (the delay: no
  input for longer than the longest delay used, and the loudest echo under -110 dB); the host
  then skips `process` on blocks of exactly silent input. It must never lie (the `tail`
  check feeds silence from the moment you say so and wants silence back). Default:
  always process.
- **Denormals:** flush tiny feedback/filter state to 0 (`if x.abs() < 1e-20`) at the end of
  `process`; the harness counts denormal samples in the output.
- **Allocation:** size delay lines and tables in `create` (for the delay: one bar at 20 bpm,
  4.6 MB). `process`, `reset` and `silent` never allocate or free.
- **Swaps:** `create` builds a clean instance and the host crossfades it in over 20 ms
  (equal power, against the old module or, from an empty slot, the dry signal), so a
  module never has to fade itself. Params carry across a swap by id (plain value), so a
  `mix`, `time` or `tone` keeps its value when you cycle past a module that has the
  same id. Don't expect the old tail to survive: it is cut by the crossfade (open question 9).
- **Actions:** the click while your page is shown reaches `actions` (the delay has none).

### What the harness checks for an effect (`just module <id>`)

| check | fails when | typical fix |
|---|---|---|
| `descriptor` | `validate()` fails | read the message |
| `output` | NaN/inf, peak over ±8, denormal samples, or output from silent input (DC, noise), at defaults, all-0/1/0.5, every stepped choice, 40/240 bpm and params sweeping | clamp feedback, flush state, remove DC |
| `bypass` | MIX 0 differs from the input by more than 1e-6 (skipped if there is no `mix`) | `dry + (wet - dry) * mix`, nothing on the dry path |
| `latency` | an impulse in does not come out on the same frame | no lookahead |
| `params` | a param changes nothing in any context | wire it in |
| `tail` | after a 0.3 s burst at defaults the output is over 1e-4 after 8 s; or `silent()` says true while something audible is still to come; (warn) `silent()` never turns true | feedback < 1, honest `silent` |
| `chunks` | the output differs by more than 1e-6 when the same audio arrives cut as 64×1, 37+27, 7+57, 32+32, 63+1 (params sweeping included) | per-sample state, `ramp.at` |
| `determinism` | two fresh instances with the same seed differ | no statics, no clock |
| `realtime` | any allocation or free in the real engine while the effect is swapped in live, played (3 param settings, params moved, a click, a tempo change) and swapped out | fixed storage, allocate in `create` |
| `cpu` | more than 2% of a core (stereo, 48 kHz) | no per-sample work you can do per block |
| `view` | panics at a size, passes NaN levels, draws nothing, (warn) the stage is identical before and after a strip drag | draw from `ctx.params` and telemetry |

`scratch/modules/<id>/`: `view-fx-empty.png` (the slot's blank page before it is filled),
`view-fx-page-a.png` / `view-fx-page-b.png` (the real app, the effect's page before and after a
strip drag) and `demo.wav` (a saw phrase dry, the effect **swapped in live at 2 s**: listen
for a click, there must be none; then every param at 0.8 in turn). Open the PNGs.
`tests/broken_fx.rs` shows each check biting on a broken effect.

For replay and tests: `Track::with_fx([colour, space, glue])` and
`oqo replay x.jsonl --colour drive --space delay --glue glue`; `crates/oqo/tests/effects.rs`
measures the delay's echo spacing from the audio at several tempos, aims an LFO at its
FEEDBK, and swaps modules by key during a replay.

### Tests that call the engine yourself

Build the engine with `oqo_harness::rig::new_engine` (or `oqo::replay::run_track`): both set
flush-to-zero on the rendering thread, as the audio thread has it (`oqo_engine::enable_ftz`).
A test that does `Engine::new` directly must call `oqo_engine::enable_ftz()` first, or its
denormal counts are false alarms (Plaits' SWARM at all-zero params; the harness's
PARTCL run). The harness' own denormal check only bites where FTZ is not available.

The stepped-choice sweep plays each choice for ~2.6 s, at most 48 runs per module in total
(`rig::MAX_CHOICE_RUNS`: Plaits' 24 models fit; above that each stepped param gets an
equal share of evenly spaced choices, always including the first and last), so `just
check` stays bounded (about 1 s for Plaits). If your module has more, say which choices
you checked yourself in the track file.

## Gotchas

- **Third-party DSP goes in `vendor/<crate>`**, never under `crates/` (everything there is a
  workspace member and gets our clippy `-D warnings`, fmt and doctests). Depend on it by
  `path = "../../vendor/<crate>"`, record source, commit and local changes in its
  `VENDORED.md` (see `vendor/README.md`).
- The harness plays notes at degree 3 and 12 in C minor from C3 (F3 ≈ 175 Hz)
  with default envelope; sounds that need a long attack still show up in the
  attack/level features, but a param that only matters in a context the harness
  never plays (e.g. a mode that needs sustain > 2 s) can read as "dead":
  widen its range or say so in the track file.
- The first `just module` builds in release (slow once). `just check` runs the
  harness in an optimised test profile (`[profile.test]` in the root
  `Cargo.toml`), ~1.5 s per module.
- If you add a module by hand: crate `oqo-mod-<name>`, add it to
  `crates/oqo-modules/Cargo.toml` and the `REGISTRY` list. That is all the
  registration there is.
