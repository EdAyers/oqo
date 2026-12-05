# Real DSP: Plaits instrument + a reverb (while Ed is away)

> **Status:** done, waiting for review/merge. **Branch:** dsp

Roadmap: "Later: Plaits port and other real DSP, once the workflow is right."
The workflow is now built (M2 harness, picker). Read AGENTS.md,
docs/methodology.md, docs/writing-modules.md (follow it as a module author:
that's also a test of the doc), docs/modules.md (Plaits fit test §13,
amendments, four-params), docs/inspiration/op-1.md ("Thoughtfully limited",
the "twist on the knob" guidance in writing-modules).

1. **`oqo-mod-plaits`** instrument. First check for an existing Rust port of
   Mutable Instruments Plaits (e.g. the `mi-plaits-dsp` crate; check licence,
   no_std/alloc behaviour, real-time safety: no allocation in render) and
   prefer it over porting C++ by hand; record the decision. Four params, one
   page, e.g. MODEL (stepped engines, or a cyclic strip through engines?),
   HARMONICS, TIMBRE, MORPH; decide with the "spend four strips on the
   largest interesting space" rule and record why. Envelope policy: host ENV
   vs Plaits' own LPG (contract fit test said `EnvPolicy::Own`, 1 voice);
   pick what plays best with our voice modes (poly via several Plaits
   voices if CPU allows; measure CPU per voice with the harness). Handle
   Plaits' internal 24-frame block vs our 1..=64 frame calls. A view that
   reflects the current model (telemetry). Passes `just module plaits`.
2. **`oqo-mod-reverb`** space effect: a good-sounding, cheap algorithmic
   reverb (e.g. a Dattorro plate or an FDN), four params (e.g. SIZE, DECAY,
   TONE, MIX), tail reported correctly (`silent()`), passes `just module
   reverb`. Render demo WAVs.
3. Friction log: anywhere the writing-modules doc or harness got in your
   way, list it in this file (the lead fixes docs).

Only add module crates + registry entries (+ Cargo.lock); a parallel
`polish` worker edits the app. Headless verification; listen-worthy WAVs in
`scratch/dsp/` for Ed.

## Done

- [x] `oqo-mod-plaits` (instrument, 24 engines) passes `just module plaits`; `crates/oqo-mod-plaits/tests/engines.rs` plays every model.
- [x] `oqo-mod-reverb` (space slot, Dattorro plate) passes `just module reverb`; `crates/oqo-mod-reverb/tests/reverb.rs` measures it.
- [x] `just check` green at each commit. Demo WAVs in `scratch/dsp/`.

## Decisions

**Existing Rust port, vendored (licence).** crates.io has only `dx7`/`fundx7` (one engine); there is no
published `mi-plaits-dsp` crate. The port exists on GitHub as `sourcebox/mi-plaits-dsp-rs` (commit
d615458, firmware 1.2, 24 engines, `no_std` + `alloc`). Licence: the port is MIT (Oliver Rockstedt) and
says it is based on Emilie Gillet's MIT-licensed code (Plaits, stmlib; the code files keep her
notice). MIT is compatible with a local repo and with any later distribution as long as the notices stay:
`crates/mi-plaits-dsp/LICENSE.txt` and the per-file headers are kept. The firmware's *samples/wavetables
and sysex banks* come with the same crate (same licence). I vendored rather than used a git dependency
so the build needs no network. `crates/mi-plaits-dsp/VENDORED.md` has provenance + local changes:
(1) no README doctest, `#![allow(warnings)]`, own lint table (it is a workspace member by the
`crates/*` glob, so it would otherwise fail our clippy); (2) `Voice::render` no longer delays the trigger
by 8 blocks (4 ms at block 24; a key should strike now); (3) `Voice::retrigger()` so a reused voice gets a
rising edge and an engine reset. Real-time safety: the port allocates only in `Voice::new`; render
is allocation-free (harness `realtime` + `tests/engines.rs` under `assert_no_alloc`, all 24 models x 5
knob corners).

**Params: MODEL, HARM, TIMBRE, MORPH.** "Largest interesting space" = which of 24 instruments x Plaits'
three macro knobs (that is Plaits' own design). MODEL is stepped (24 labels, ordered by family not
firmware order: oscillators, FM, textures, ensembles, struck, drums, so a stroll along the strip walks
through related sounds). Plaits' own FM-amount, decay and LPG colour are not worth strips (decay = host
ENV; pitch = keys). Not a cyclic strip through engines: an engine change is a jump (state reset), so
a stepped strip is the honest control, and it cannot be an LFO target, which is right. Twist: the three
knobs *mean something different per model* (VA: detune/shape/pulse width, KICK: tone/punch/decay); that
is the sound design of Plaits and is a conscious exception to "a param's meaning never depends on
another" (the model is the instrument).

**Envelope: `EnvPolicy::Host`.** Own (Plaits' LPG ping) would give no sustain, no ENV page and break
legato/glide, which our voice modes rely on. With Host every model plays in every voice mode and the
user shapes the amplitude on ENV. Plaits' trigger input is wired the way its own firmware wires it for
the engines that need it: the 3 DX7 banks, string, modal, kick, snare, hat get a rising edge on note-on
(high while held), so they strike and decay on their own; the other 16 run unpatched (continuous
oscillators). Plaits' LPG is bypassed for struck engines by design of the firmware and unused otherwise.

**Voices.** 8 created, 6 by default (host can set fewer). CPU measured below: ~0.15-0.3% of a core
per voice, so 8 would also be fine; the cap is 8 only because telemetry has one word per voice.

**Block adapter.** Plaits renders fixed 24-frame blocks; the host calls with 1..=64. A FIFO re-blocks:
a block is rendered at the host frame where the FIFO runs dry, with params and pitch read from the
host's ramps *at that frame* (`.at(i, n)`, never `.to` and never looking ahead inside the call), so the
output depends only on the voice's own sample count: `chunks`, `modes` (glide, legato, steals) are
exact (0.00000% of peak). Pitch is sampled once per block (0.5 ms): glide is a staircase of 24-sample
steps, inaudible.

**Stereo.** OUT = mid, AUX = side (0.8 M +/- 0.3 S), so engines with an AUX give width and fold to mono
unharmed. Loudness trim per model (`MODEL_GAIN`) so physical models/hat are not 15 dB under the oscillators.

**Reverb: Dattorro plate.** Cheap (0.4% of a core stereo incl. harness input generation), smooth, no
FDN tuning pain. Params: SIZE (scale of every tank delay 0.3x-1.5x, slewed 100 ms, interpolated: moving it
bends a ringing tail like tape), DECAY (RT60 0.3-20 s, measured accurate within 35% above the
floor; the top freezes the room: input fades out, loop gain -> 0.9995, DC blocker in loop), TONE
(in-loop damping lowpass 0.8-14 kHz: how fast the treble dies), MIX (dry + (wet-dry)*mix, default 30%).
Fixed: input diffusers, allpass coefficients, 1 Hz / 0.7 Hz modulation of two tank allpasses, no
pre-delay. `silent()` watches the pre-gain tank nodes over a 2 s window (longer than one trip round the
tank at SIZE 1) for < -134 dB; tested at SIZE 0/1 x DECAY 0.3/2.5/11.5 x TONE 0/1 (never lies; says true
~2.5 s after the tail is -120 dB). Loop gain is applied in three places so a short DECAY is short in a
big room.

## Evidence

- `just module plaits`: all pass; CPU 0.14% of a core per voice (default VA model, harness).
- Every model (`cargo test -p oqo-mod-plaits --release --test engines -- --nocapture`): a 2.8 s phrase of
  1+3 voices (480-frame callbacks) costs 0.16-0.87% of a core; FM engine the worst (0.87%), most 0.25-0.5%
  (so ~0.1-0.3% per voice). Voice struct 48 KiB. No NaN, no denormals (FTZ on, as the audio thread), no
  allocation, peaks <= 0.42 at defaults. Pitch: VA, VCF, PD, WSHAPE, ADD, WAVES, GRAIN, TERRAIN within
  1 cent of F3 (174.6 Hz); others are noise/chord/percussive (octave-ambiguous for the detector).
- `just module reverb`: all pass; 0.48% of a core. Tail: peak 0.12 at 0.3-1 s, 2e-10 in the last second,
  `silent()` true at 8.0 s. RT60 measured (Schroeder T20): size 0.5: 1 s -> 1.11, 2.5 -> 2.39, 6 -> 5.54;
  size 1: 2.5 -> 2.44, 6 -> 5.79; floor ~0.45 s (size 0), ~0.8 (0.5), ~0.86+ (1). Wet rms 0.48 vs dry
  0.58 for noise; L/R correlation 0.01 (wide). Frozen room: -2.8 dB between 1-2 s and 6-8 s.
- Looked at PNGs in `scratch/modules/{plaits,reverb}/`.

## Try it (for Ed)

Listen first (headless renders, in `scratch/dsp/`):
`open scratch/dsp/plaits-models.wav` (all 24 models, 2.8 s each: one note, then a 3-note chord, in the
order of the MODEL strip; first is VA at 0 s, one every 2.8 s), `reverb-all.wav` (arpeggio dry, room,
plate default, dark hall, frozen, then clicks through the plate; the separate `reverb-*.wav` are the
same), `plaits-reverb-session.wav` (the `oqo synth` demo played by Plaits through the reverb).

Play it: `just run --module plaits --space reverb` (keys play; strips = MODEL HARM TIMBRE MORPH; `6` is
the reverb page).
1. MODEL strip: walk all 24. Is the order a good walk? Is any model a letdown on isomorphic keys
   (SPEECH/NOISE/PARTCL are not really pitched keys)? Does KICK/SNARE/HAT feel right on the keys?
2. HARM/TIMBRE/MORPH on VA, FM, DX BNK1, STRING, KICK: does each strip feel like it does something
   different per model without being a dead zone?
3. ENV page on STRING and KICK (they decay by themselves): is it right that ENV also applies?
4. Poly: hold 6 keys on CHORD or SWARM: any crackle or CPU trouble?
5. Reverb: SIZE while a tail rings (tape bend: nice or odd?); DECAY to the top (freeze: does it
   grab what rings? is it a good gesture?); TONE low = cave; MIX default 30% too much/little?
6. Reverb on the drums (KICK, HAT): does it pump or smear?

## Assumptions

- Vendoring MIT code into `crates/` is acceptable (no network at build time, nothing to publish).
- Plaits at 48 kHz is the reference rate; at 44.1 kHz the port says "noticeable differences in sound".
  Not tested at 44.1 (the harness runs 48 kHz).
- Host ENV on top of Plaits' self-decaying engines is what Ed wants (see Try it 3); swapping to
  `EnvPolicy::Own` + a DECAY strip is a small change if not.
- 6 default voices for Plaits; `about` lines written for the picker.
- Edited `crates/oqo/tests/effects.rs` and `module_picker.rs` (not module crates): see Friction.

## Friction log

1. **Registering a module breaks app tests.** `crates/oqo/tests/module_picker.rs` and `effects.rs`
   hard-code the cards of each picker (saw+fm, empty+delay) and the finger's x position on them
   (`DRIVE_X = 0.75` = "the right card"). A third instrument and a second space effect shifted the cards,
   so five tests failed and I had to edit them (to `FM_X = 0.5`, x 0.5 on the space picker, and card
   lists). That is a conflict risk with the parallel `polish` worker and it will bite every module author:
   tests should find a card by id (a helper `x_of(slot, "fm")`), not by position. (I did the minimal fix.)
2. **The harness only plays the default value of stepped params for instruments**, so 23 of PLAITS' 24
   models were untested by `just module`. Effects/modulators sweep every stepped choice; instruments
   should too (output/realtime/cpu per choice). I wrote `tests/engines.rs` instead. The doc should also
   say: after a stepped param, `ctx.params.index()` is `to`; use it only for slow decisions.
3. **`Ramp::at(i, n)` is the value at the *end* of frame i** (`(i+1)/n`), the doc says "value at frame i";
   it matters only for exact alignment.
4. **A sub-block lookahead is a `chunks` failure that the doc does not name**: reading
   `pitch.at(min(i + 12, n - 1), n)` (a perfectly reasonable "middle of my 24-frame block") fails
   `modes` under glide with a message about `.from/.to`; the doc should say "never look ahead inside
   the call: read at the frame you are rendering". The message did lead me there.
5. **Telemetry cannot carry a signal picture for a polyphonic instrument** (latest wins, shared by
   voices), so a scope needs view-side history. Worked fine (the view keeps its own ring), but the doc
   should suggest it.
6. **Vendoring a crate under `crates/`** makes it a workspace member (glob), so it gets our clippy
   `-D warnings`, fmt check and doctests. Needed its own `[lints]`, `#![allow(warnings)]` and removing
   `#![doc = include_str!(README)]`. A `vendor/` directory excluded from the workspace would be cleaner
   (needs a root `Cargo.toml` edit, which I was told not to touch).
7. **Offline tests need `oqo_engine::enable_ftz()` by hand** to match the audio thread; without it
   denormal counts are false alarms (SWARM at all-zero params). Mention in the guide (section on tests
   that call the engine directly).
8. The writing-modules doc is otherwise accurate; the instrument section is short on stepped-param
   *labels* (no length limit stated; I used <= 7 chars like names) and on what `about` should read like.
9. `just new-module reverb --kind effect` leaves `about` as `TODO`, which fails `cargo test -p
   oqo-modules` (as documented): fine, but the `slot: Colour` default meant forgetting to set `Space`
   would put a reverb *before* the space slot silently. Maybe ask for the slot on the command line.

## Decisions / feedback
