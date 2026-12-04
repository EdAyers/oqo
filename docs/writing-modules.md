# Writing an oqo module

Task-oriented. You know Rust, not oqo. The contract is
[`modules.md`](modules.md) (read §3 params and §6 voices if something here is
unclear); you do **not** need to read the engine.

Today only **voiced instruments** (a `Voice`: one note's DSP, the host does
polyphony and the envelope) run in the host and the harness. Sequencers, raw
instruments, effects and modulators arrive with M4–M6; their traits already
exist in `crates/oqo-module/src/module.rs`.

## The loop

```
just new-module pluck     # crates/oqo-mod-pluck, registered, compiles, plays a sine
just module pluck         # harness report: numbers, PNGs, a WAV to listen to
just run --module pluck   # play it (Z/A/Q rows = keys, trackpad strips = params)
just check                # the gate; runs the harness for every registered module
```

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
  jumps (no smoothing). DSP: `RATIOS[ctx.params.index(p::RATIO)]`. View:
  `ctx.params[p::RATIO]` is that index as an `f32`, so
  `RATIOS[(ctx.params[p::RATIO] as usize).min(RATIOS.len() - 1)]` (see
  `crates/oqo-mod-fm`). The strip shows the label; for a number in the DSP or
  view you index your own const table.
- `id` is forever (presets key on it); `name` ≤ 7 chars (a strip label).
- **Defaults are plain units** (Hz, cents, index), not 0..1.
- Curves: `Linear`; `Exp` (equal travel = equal ratio: cutoff, rate; needs
  `min > 0`); `Pow(k)` (resolution at the low end: drive, vibrato).
- ≤ 4 params per page, ≤ 3 pages (so ≤ 12 params); every param on exactly one
  page. Prefer 4-8 params in total. Strip 1..4 = left to right.
- **A param's meaning never depends on another param** (no "if mode == x then
  cutoff means...". Split it instead).
- Keep `p::NAME` in `lib.rs` equal to the index in `PARAMS`.
- You do not write ENV (attack/decay/sustain/release) or voice settings: the
  host adds an ENV page after yours and multiplies each voice by its envelope.
  (Opt out with `EnvPolicy::Own`: then your voice must return
  `VoiceStatus::Done` when silent.)
- `ModuleDesc::validate()` checks all of the above (the harness runs it).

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
  at frame `i`**: use it for anything audible instead of your own lerp. For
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
  struct; telemetry is the one shared thing: write only your slice).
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
| `output` | NaN/inf/denormals at default, all-min or all-max params; silent (< 0.02 peak); clipping (> 0.95 peak) or rms > 0.5 | clamp inputs (cutoff < Nyquist), lower gain |
| `params` | sweeping a param across its range (two notes) changes none of: level ≥ 1 dB, brightness ≥ 8%, attack brightness, envelope shape ≥ 1.5 dB, beating, pitch ≥ 0.6%, pitch wander ≥ 12 c, stereo width | wire the param into `process`, widen its range |
| `realtime` | any allocation or free during process/start/reset | preallocate in `create` |
| `chunks` | output differs > 0.01% of peak (-80 dB; the saw and fm differ by exactly 0) when the host cuts `process` calls at other places (every 61 frames, every frame near notes, fibonacci). The message names the note event nearest the first difference | advance state by `ctx.frames`, not per call; use `.at(i, n)`, not `.to`, for audible values; no per-call LFO steps |
| `release` | voices still active 2.5 s after note-off, or sound after they are freed | return `Done` (Own policy), clear state in `reset` |
| `modes` | in any of 7 voice-mode scenarios (poly, poly+glide, mono, legato, mono+glide, legato+glide, 2 voices with steals): NaN, a voice still active 2.6 s after the last note-off, a **click** (a sample-to-sample jump > 2x the settled sound's, in the first ms after the host moves a sounding voice) or output that changes > 0.01% of peak when sub-blocks are split | derive pitch from `ctx.pitch.at(i, n)` per frame; keep phases continuous; return `Done` |
| `cpu` | > 3% of a core per voice at 48 kHz | cheaper inner loop |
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

## Gotchas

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
