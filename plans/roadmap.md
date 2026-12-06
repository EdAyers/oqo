# oqo — design sketch and roadmap

> **Status:** Phase 2 built (M0–M7 + UX pass, Plaits, reverb, click). Phase 3 v0 design agreed with Ed (`plans/looper-design.md`); building: tracks + songrec, then looper.
>
> Came out of a conversation while writing the 2026 update to Ed's OP-1 post
> (copied to [`docs/inspiration/op-1.md`](../docs/inspiration/op-1.md), see
> "Can I get my dream groovebox without special hardware?").
>
> This file is the design sketch + roadmap. Decisions marked **(decided)** are
> settled; everything else is a hypothesis to test by prototyping, not by
> designing upfront. Only the lead session edits this file (see
> [`docs/methodology.md`](../docs/methodology.md)); per-track detail goes in its
> own `plans/<track>.md`.

## Goal

An instrument for sketching and performing songs on a MacBook alone, with the
OP-1's _principles_ (not its aesthetics or numbers):

- Fun and immediate. Doesn't need your eyes on the screen.
- No pointer UI. Keyboard for discrete input, trackpad for continuous input.
- Thoughtfully limited. Every limit should buy a simpler mental model.
  Limits that only cause tedium (sample prep, entering patterns) are bugs.
- Hackable. A small module contract that's easy for me (and agents) to write
  modules against.
- Always evolving. In-app feedback goes to an agent, which hot-updates the app
  while I play.

## Design

Everything here is just initial sketch, not a strict spec!

### Hardware-derived numbers

Don't copy the OP-1's 4s. Pick numbers that fit the MacBook:

- **Number row (1–9)** → tracks / presets / loop variations, so each is one keystroke.
- **4 letter rows** → the playing grid.
- **Params per module = 4 (decided, gesture lab).** One per absolute
  trackpad strip. This freezes the _standard surface_, not the contract:
  params are typed (continuous / bipolar / cyclic / stepped-categorical), and
  the surface that maps touches to params is a host layer, so other gestures
  (twist, scroll, raw touch for an XY instrument) stay possible later.
- **No hidden layers.** No shift-for-more-params. Each module gets at most
  **one action** (trackpad click / force-click), e.g. re-roll, freeze,
  tap. If a module needs more, it's two modules.

### Keyboard

- Letter keys form an **isomorphic grid** (rows a fourth apart, à la
  Linnstrument/Push), not a fake piano.
- **Global scale lock.** Set the key/scale once; every module follows it.
- **Chord mode.** Same grid, each key emits a diatonic chord; modifiers add
  7th / sus / inversion. Chord mode is a sequencer, chained into the next
  one (e.g. chord → arp) **(decided, M0)**.
- **Modifiers (decided, M0):** shift = settings layer only; ctrl / opt are
  note modifiers (chord 7th / sus / inversion etc.); cmd is app-level.
  ~~←/→ cycle pages, shift+←/→ reach the host pages.~~ Superseded (UX pass,
  Ed: "navigating to page X shouldn't require knowing I'm on page Y"):
- **Numbered pages (decided, UX pass):** each *slot* owns a number-row key
  that never shifts: 1 shape seq, 2 play seq, 3 instrument, 4 ENV, 5 colour,
  6 space, 7/8/9 modulators, 0 SONG, shift+0 master glue. Empty slot = blank
  page (the picker opens there). shift+number = that page's shift layer
  (SETTINGS, ROUTING). ←/→ remain as secondary stepping. Hold 7/8/9 + touch a
  strip = aim that modulator.
- **The built-in keyboard holds at most 6 keys** and ghosts on some shapes
  (both home rows, adjacent-row blocks; see `plans/gesture-lab.md`). Design
  for ≤ 6 held keys; big chords come from chord/sequencer modules.
- fn + letter triggers system shortcuts, so fn is not a usable modifier.
- Hold `?` to overlay the key legend for the current mode.

### Trackpad

**Decided (gesture lab):** 4 vertical strips, **absolute** (position =
value). Ed preferred these to relative strips, against his prior. Finger
count selecting the param pair also played very well, and stays a
candidate if 3-finger system gestures can be disabled for oqo.

Findings: pressure has a floor (~20 raw) and a hard-push max (~4000, 0–1000
comfortable), so it's not a reliable modulator. A haptic click per value step
is distracting; one click on crossing into another lane may be better (to try).
The system still takes 3/4-finger swipes, pinch, the right-edge swipe and
cmd-tab (see TODO).

Original candidates:

- 4 vertical strips (encoder per strip)
- two x/y pads (left/right halves)
- one x/y pad, finger count selects the param pair
- relative (endless encoder) vs absolute (position = value) -> imo relative is better.
- Force Touch pressure as velocity / aftertouch / extra axis
- haptic detents and downbeat ticks via `NSHapticFeedbackManager`

Wildcard: the lid-angle sensor on recent MacBooks as a continuous controller.

### Screen

- Monospace, character-grid aesthetic (Pragmata Pro, algorave vibes), drawn
  on the GPU so there's sub-cell animation (braille dots = 2×4 px per cell),
  glow, etc.
- Readable in peripheral vision: each mode has a full-screen colour identity,
  the beat pulses on the screen edge, and param colours always sit in the same
  screen regions as their trackpad zones.
- The screen teaches you. Every module has a playful visualisation that
  reflects its params.

### Signal model

Every track has the same shape:

```
keys → sequencer → sequencer → instrument → effects → track
```

module kinds: **sequencer, instrument, effect**, and possibly **lfo/modulation**.

- **Sequencers transform note events.** Input is what you play, output is
  notes. Scale lock, chord mode, arp, Endless-style step entry, Grids,
  Euclid and Marbles-style randomness all fit this one shape.
- **Two fixed sequencer slots per track (decided, M0):** a "shape" one
  (chord) then a "play" one (arp).
- **Instruments** turn notes into audio (synths, samplers, drum kits).
- **Effects** process audio.
- **lfo** modulation of parameters (see section below, might not be needed)

### Effects: fixed slots, fixed jobs

A middle ground between one effect (OP-1) and unlimited chains (faff):

- per track: one **colour** slot (drive, filter, crush) + one **space** slot
  (delay, reverb)
- master: one **glue** slot (compressor, tape)

Never reordered, never added to, so the screen layout and mental model don't
change. To revisit after playing with it.

### Modulation: motion recording

**Model (decided, Phase 2 brainstorm):**

- Every param has a **base value**: set by its strip, recorded by motion
  recording (the host owns this; no module knows about recording).
- **Modulators** are a module kind whose output is a control signal (LFO,
  envelope follower, random, ...). Their params are ordinary params, so they
  can be motion-recorded too. Wobble bass = LFO → cutoff, then record the
  LFO's rate.
- **Up to 2–3 modulators per track, each with one target** (option "b":
  more than the OP-1's one LFO, much less than a mod matrix). Depth is added
  to the base value. No cycles.
- Modulation depth is a setting, not itself modulatable/recordable (weak
  conviction; revisit if missed).
- Per-voice modulation is not built at first, but the contract must not rule
  it out (the host envelope is per-voice already).
- **Routing is host-owned (decided with Ed before M5).** A modulator module
  keeps all 4 strips for its own musical params. The host adds a ROUTING page
  as the shift layer of each modulator page (like SETTINGS on ENV): TARGET +
  DEPTH (maybe polarity / retrigger). TARGET and DEPTH are host params, so
  recordable and randomisable (target-hopping mid-loop is a feature). This
  supersedes "depth not recordable" and the old MOD-page-of-depths. Why: the
  OP-1 spends 3 of 4 LFO params on DEPTH / MODULE / PARAM and it's clunky.
- **Two ways in, both write TARGET:** shortcut = hold the modulator's page key (7/8/9 since the UX pass) + touch any strip
  (lands on that modulator's ROUTING page to set depth); picker = touching
  TARGET opens a 2D map of the track (columns = modules in signal order,
  rows = params), trackpad absolute over the map, lift to select, live
  preview, a key for a random target (serendipity). Experiment: 2D map vs a
  page-ordered one-strip list.
- Targets: anything on the track (that's what the standard interface is for).
  First patch: wobble bass (LFO → cutoff, record the LFO rate).

### Arrangement: looper (decided-ish)

- Tracks are loops; loop length is snapped to bars, set by the first recording.
  loops can have multi-bar or a fractional-power-of-two length
- Number keys pick a variation slot per track (a tiny clip launcher). **Open:** number keys now select pages (UX pass); needs a new home.
- The **song is a stereo recording of a performance**. You arrange by playing.
- An **always-on ghost recorder** captures everything, so improvised ideas are
  never lost. This replaces undo.
- Stereo throughout (decided). Tape/loop length is not artificially limited.

### Creative assistance rule

Generators can be **played, but not prompted**. Scale lock, chord keys and
generative sequencers produce material, but you steer them live and have to
perform/record the result. AI is for building the tool, not for making the music.

## Architecture

### Language and platform (decided)

- **Rust**, native macOS. Not web: the browser can't give raw multitouch,
  haptics, reliable modifier/cmd capture, or low-latency audio input.
- **Audio (decided, spike-audio):** `cpal` + `rtrb` SPSC ring for events,
  64-frame buffers. Measured key → samples handed to CoreAudio ~2ms median
  (built-in speakers add ~16ms of their own DSP). Callback runs under
  `assert_no_alloc`.
- **Multitouch (decided, spike-input):** own `dlopen` FFI to the private
  `MultitouchSupport` framework, ~126Hz frames, needs no permissions.
- **Keys (decided):** captured by the focused app window (winit), not a
  terminal or `CGEventTap`, so no Input Monitoring prompt. Revisit only if
  something we need (cmd-combos, fn) can't be captured that way.
- **Caps Lock / F13 are reserved (decided).** Ed remaps Caps Lock → F13
  system-wide for text completion; oqo never binds or grabs it
  (`oqo_io::Key::is_reserved`).
- **UI (decided, spike-gfx):** native wgpu grid renderer (Metal), headless
  frame → PNG. Ed: "looks fantastic". Raylib and webview dropped.

### Record/replay boundary (decided)

Every input and output crosses a boundary where it is converted to our own
types and can be recorded and replayed headless:

- input: raw MultitouchSupport frames / key events → `TouchFrame` / `KeyEvent`
  at the edge, loggable to a file;
- audio: the engine can render offline (input log → WAV);
- screen: frames can be rendered headless to PNG.

This gives agents "senses" (see [`docs/methodology.md`](../docs/methodology.md#senses)),
and is the same machinery as the feedback key (Phase 4).

### Process split

- **Engine process:** small, stable, rarely changed. Audio I/O, clock,
  scheduler, module host. Real-time safe.
- **Control/UI process:** input, screen, state, agent integration. Changes
  constantly and gets hot-reloaded.
- They talk over shared-memory ring buffers (or OSC to start with). If the UI
  crashes, the music keeps playing (the scsynth/sclang model).

### Module contract (decided in principle)

A module = **DSP + N params + optional action + visualisation + presets**.

**v1 contract: [`docs/modules.md`](../docs/modules.md)** (accepted by Ed,
M0), types in `crates/oqo-module`. Notable outcomes of the fit test: cyclic
and many-choice params use relative strip motion (absolute elsewhere); drum
kits declare a pad layout; decay lives on the ENV page; delay time is stepped
divisions + fine; per-track seeds keep randomness replayable.

Shape (decided, Phase 2 brainstorm; details in `docs/modules.md` once M0 lands):

- **Kinds:** sequencer (notes → notes), instrument (notes → audio),
  effect (audio → audio), modulator (→ control signal).
- **Host owns param values** (stored as one number, typed by the module,
  smoothed by the host). That makes recording, modulation, presets, state
  and hot swap generic.
- **One action** = trackpad click ("press the encoder").
- **Pages, 4 strips each.** Every instrument gets a host **envelope page**
  (A D S R) whose shift layer holds technical settings (portamento,
  poly/mono/legato, voice count, bend range). Shift here is fine: settings,
  not performance.
- **Host-managed voices.** A _note_ is an event (pitch, velocity, start,
  end); a _voice_ is one running copy of the instrument's DSP playing a note.
  Module authors write one voice; the host allocates/steals, runs the
  per-voice envelope and the mono/legato/glide policy. Engines with their own
  envelope (Plaits' LPG) can opt out; drum kits/samplers get the raw
  note-event interface.
- **Notes are scale degrees** (+ optional chromatic offset), resolved to
  pitch with the global scale, so sequencers and engines are scale-aware.
- **Visuals are telemetry-driven:** the DSP half publishes a small fixed
  struct per block; the view half (UI process) draws from params + telemetry.
- **Module swaps crossfade** (~20ms) so changing an effect never clicks; the
  same mechanism serves hot reload.
- **Hosting is deferred to Phase 4.** Modules compile into the engine behind
  a Rust trait until hot reload needs more. Rules that keep the door open:
  state is plain data, no pointers out, no allocation after init, rebuildable
  from params + preset.

Open questions:

- How modules are hosted: native dylib vs **WASM** (wasmtime / wasm3). WASM
  gives sandboxing, so agent-written modules can't take down the engine, plus
  language freedom (Zig modules are possible again). The cost is some
  performance. Faust via libfaust JIT is another hot-reload route.
- How state carries across a hot swap: params + preset state only? Run old
  and new side by side, crossfade, and keep the old one for rollback. -> this question is also important for normal use - when an effect is swapped out, you don't want it to click etc

### State

- Project state is **one plain serialisable document** (tracks, loops,
  motion lanes, module params, presets). -> possibly don't need motion lanes if we store the audio of the loops rather than sequencer data. I kind of lean towards storing the audio because then we are free to mutate code in modules without worrying about breaking other songs. It also becomes more complex managing The main downside of directly storing the audio is it's harder to do param variations, one off fills and sequencer variation.
- **Every input is logged as an event.** That gives replay, rollback, and
  reproducible bug reports.

### Timing

- Sample-accurate event timestamps, one master clock for loops, sequencers and
  time-stretch.
- Explicit input quantisation policy.
- Detect Bluetooth output (~150ms+ latency) and warn.

### Borrowable DSP

| Library                                                              | Licence                  | Use                                          |
| -------------------------------------------------------------------- | ------------------------ | -------------------------------------------- |
| Mutable Instruments eurorack (Plaits, Rings, Clouds, Grids, Marbles) | MIT                      | instruments, drums seq, randomness           |
| Airwindows                                                           | MIT                      | quirky few-param effects                     |
| DaisySP                                                              | MIT                      | general synth/effect building blocks         |
| Signalsmith Stretch                                                  | MIT                      | time-stretch for loop sync / tape tricks     |
| Faust + libraries                                                    | compiler GPL, output any | writing new DSP, JIT hot reload              |
| aubio                                                                | GPL                      | onset/pitch detection (auto-chop, auto-root) |
| fundsp, nih-plug                                                     | MIT/ISC                  | Rust DSP / plugin plumbing                   |
| Surge, Vital                                                         | GPL                      | only if the project goes GPL                 |

### Software factory

- A **feedback key** captures the last ~30s of input events, a state
  snapshot, an audio clip and the logs, and queues an agent task with them.
- Every hot update is a git commit; a key combo rolls back to the last version.
- Automated guards for agent-written code:
  - no allocation / locks / logging on the audio thread
  - offline render tests: NaN/denormal, CPU budget, level blow-ups
  - loudness/spectral checks rather than bit-exact goldens (avoid flakiness)
- "Does it sound good / spark joy" stays a human judgement.

## Roadmap

Ordered by risk. Each phase ends with me playing with it and deciding what
to change.

### Phase 0 — setup ✅

1. [x] decide on a name - let's go with 'oqo', it doesn't mean anything
2. [x] make a new repo in ~/oqo (local only, no remote)
3. [x] decide on agentic software methodology - eg conventions on planning, inter-agent communication, worktrees etc.
       → [`docs/methodology.md`](../docs/methodology.md), `AGENTS.md`, `.agents/skills/`, `.pi/`
4. [x] move this plan to the new repo (+ copy of the OP-1 post in `docs/inspiration/`)
5. [x] `just check` gate green on a placeholder Cargo workspace

### Phase 1 — Gesture lab + latency check + derisk architecture choices ✅

goal is to make a 'hello world' with a minimal demonstration of all the io we need, graphics and a gesture lab
whose purpose is to try to figure out a good first version of using trackpad as encoders so that we can pin down a parameter number.

#### gesture lab

minimal app: raw multitouch + keyboard in, one simple synth out, a hotkey
to switch between candidate trackpad mappings.

Acceptance:

- Measured key → sound latency is acceptable (target < 10ms excluding output device).
- Built-in keyboard tested for ghosting/rollover on chord shapes on the grid layout.
- A trackpad mapping chosen, and N (params per module) frozen.
- Can play keys with one hand and control params with the other without
  looking at the screen.

Result ✅: key → samples to CoreAudio ~2.4ms median through the window path;
rollover tested (max 6 keys); absolute strips chosen, N = 4. Ed: "all pretty
fun!". Details in `plans/gesture-lab.md` and `plans/spike-*.md`.

### Phase 2 — Engine + module contract ✅ (built)

Workflow first (for players and for agents writing modules), sound second.
Engine ⇄ control is a message protocol (commands in, telemetry out) over
`rtrb` in one process; splitting into two processes later is a transport
change. Each milestone ends with something Ed plays (except M0, a doc review).

- **M0 — Contract on paper. ✅** `docs/modules.md`: kinds, typed params, pages,
  host envelope + voices, note representation, modulation model, telemetry,
  action, presets, swap rules. Fit-tested by sketching 5 very different
  modules against it (simple synth, Plaits, drum kit, arp, delay, an
  OP-1-style tombola).
- **M1 — Engine skeleton. ✅** The gesture-lab synth as the first module on the
  real host: absolute strips, generic param screen, record/replay → WAV +
  PNG. Includes the Phase 1 polish (windowed, Esc releases the trackpad).
- **M2 — Module authoring workflow. ✅** `just new-module <name>`, an automatic
  harness for every module (offline render, NaN/level, each param audibly
  matters, viz PNG, no allocation), a doc a fresh agent can follow. Proof: an
  agent writes a second module in one sitting.
- **M3 — Envelope page + voice modes** (poly / mono / legato / glide). ✅ (Ed: good)
- **M4 — Sequencer kind.** Scale degrees, a clock, arp, chord → arp chain. ✅ (Ed: good)
- **M5 — Modulation.** ✅ (Ed: good; 2D map picker kept) Modulator kind, 2–3 slots per track, prototype the
  target-assignment UX.
- **M6 — Effect slots** (colour, space, master glue) with click-free swaps. ✅ (built; Ed to try)
- **M7 — Module picker.** Choosing modules with keys only. ✅ (built; Ed to try): press a page's number again → cards of compatible modules, rest to audition, lift keeps, Esc restores.
- Later: Plaits port and other real DSP, once the workflow is right. Started: `plaits` (vendored Rust port) and `reverb` built while Ed was away.

### Phase 3 — Looper + motion recording

Design: `plans/looper-design.md` (v0 agreed: F1–F8 tracks + F12 master,
number keys = pages, Space play/stop, Return record, loops of 1/2/4/8/16
bars recording the performance, hold Backspace to erase, option = mix).
Slices: **tracks** (8 chains, F-keys, MIX page, master, mute/solo) and
**songrec** (cmd+R → WAV), then **looper** (record/playback).


- Multiple tracks, bar-snapped loops, variation slots on the number keys.
- Motion lanes per param.
- Ghost recorder + stereo master recording.
- First character-grid visual design pass.

### Phase 4 — Feedback key + hot reload

- State document + input event log.
- Module hot-swap with crossfade and rollback.
- Feedback key → agent task → hot update loop, end to end.

### Phase 5+ — Grow it by playing

Roughly in order of how much I miss them:

- Chord-mode sequencer
- Grids-style drum sequencer with fills/variations
- Drum sampler with auto-chop (onset detection) and auto-root
- Dr.Rex-style loop slicer
- Envelope follower / sidechain
- More instruments and Airwindows-style effects, each given the
  "N params + visualisation" treatment

## Open questions

- Module hosting: dylib vs WASM vs Faust JIT (or a mix). Deferred to Phase 4.
- Modulation target assignment UX without a pointer (M5 prototype).
- Is the fixed colour/space/glue effect layout right, or too restrictive?
- How many tracks? (9 because of the number row, or fewer?)
- Saving/projects: how much persistence before it undermines "throw things away"?
