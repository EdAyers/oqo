# Module contract (Phase 2, M0)

> **Status:** done, accepted by Ed. **Branch:** module-contract

## Goal
Write `docs/modules.md`: the module contract, on paper, precise enough that
M1 (engine skeleton) and M2 (authoring workflow) can be built from it, and a
fresh agent could write a module against it. Ed reviews it; no engine code yet.

The shape is already decided: read the "Module contract", "Modulation",
"Keyboard", "Trackpad", "Signal model", "Effects" sections and the Phase 2
plan in `plans/roadmap.md`. Your job is to make it concrete and find where it
breaks, not to reopen settled points (if you think one is wrong, say so under
"Challenges" with a reason; don't silently change it).

## Deliverables
1. `docs/modules.md`, covering at least:
   - the four kinds and their I/O (sequencer, instrument, effect, modulator);
   - param descriptors (name, type: continuous / bipolar / cyclic / stepped
     with labels, range + curve, unit/format, default) and how the host stores,
     smooths and maps them; the surface layer (strips) is separate;
   - pages (engine page, host envelope page + shift settings page, modulation
     page), the one action, presets;
   - notes: scale degree + chromatic offset, velocity, start/end, how the
     global scale resolves pitch, how sequencers see notes, chaining;
   - voices: host-managed allocation/stealing, per-voice host envelope,
     mono/legato/glide policy, opt-out for engines with their own envelope,
     raw note-event interface for drum kits/samplers;
   - modulation: base value + modulator output, 2–3 modulators per track with
     one target each, no cycles, where per-voice modulation would slot in later;
   - telemetry: fixed-size struct published per block, how the view half reads
     it; what the view half may and may not do;
   - lifecycle and real-time rules: init (allocation allowed) vs process (no
     alloc/locks/syscalls), plain-data state, rebuild from params + preset,
     crossfaded swap;
   - the engine ⇄ control message protocol at the level the contract needs;
   - a Rust sketch of the traits/types (in the doc, as code blocks; compiling
     is a bonus, e.g. a tiny `crates/oqo-module` with only types and a doc
     test, if it helps prove the shapes hold together).
2. **Fit test:** sketch these against the contract, each as a short section
   or appendix (params with types, pages, telemetry fields, what the
   visualisation draws, any contract friction): the gesture-lab synth,
   Plaits (one engine is enough), a drum kit, an arpeggiator, chord mode
   (chained into the arp), a delay, an LFO modulator, an OP-1-style tombola
   (random note generator as a spinning drum). Record every place the
   contract had to bend, and how you resolved it.
3. A list of open questions for Ed, each with your recommended answer.

## Constraints
- Ed's worries to respect (from the brainstorm): don't lock out cyclic and
  categorical params, encoder-press-like actions, or non-strip gestures
  later; don't overbuild them now either.
- Look at prior art briefly and cite what you borrow: OP-1 (see
  `docs/inspiration/op-1.md`), nih-plug / CLAP param + voice models,
  Mutable Instruments Plaits/Marbles, VCV Rack's module API.
- Keep the doc readable by Ed: lead with a one-page summary, put detail after.

## Done when
- [x] `docs/modules.md` written, summary first.
- [x] All 8 fit-test modules sketched, friction recorded (§13, §14).
- [x] Open questions + recommendations listed (end of doc).
- [x] `just check` passes (types crate `crates/oqo-module`: param maths, Scale, descriptor validator, 8 declared modules, chord→arp run through the `Sequencer` trait).

## Try it (for Ed)
Read `docs/modules.md`: the Summary, then §13 Fit test, §14 bends, Challenges,
Open questions. Checklist:
- [ ] Does the one-page summary match what you want a module to be?
- [ ] Challenge 1 (shift) and Challenge 2 (2 sequencer slots): agree?
- [ ] Relative strips for cyclic / many-choice params (F1, F10): acceptable?
- [ ] Decay living on the ENV page (F9, question 5): acceptable?
- [ ] Delay as stepped TIME + FINE (F5, question 10): your taste call.
- [ ] Anything in the 8 module sketches you'd never want to play?
`cargo test -p oqo-module` runs the declarations and the chord → arp chain.

## Assumptions
- Block/control rate: sub-blocks of ≤64 frames, split at every note/action; params and modulation per sub-block with a `Ramp`; no audio-rate modulation.
- Audio bus: stereo planar f32. Param storage: normalised f32; modules get plain values.
- Param limits: ≤7-char names, 4 per page, ≤3 engine pages (≤12 params).
- Telemetry: fixed 64 × f32 latest-value cell per module, events as counters.
- Host pages: ENV (A D S R); shift SETTINGS (MODE, VOICES, GLIDE, BEND); MOD page = three bipolar depths. All under `Slot::Host`, same `ParamDesc` machinery.
- Two sequencer slots, three modulator slots per track (see Challenge 2).
- Modulators cannot target modulator params (no cycles by construction); sidechain reads the other track's previous sub-block.
- Swap carries params + held notes, 20 ms linear crossfade, old module returned for off-thread drop.
- NoteId is u64 with derived children (`id<<4|i`). Mods = ctrl/opt only.
- Grid layout: key right +1 degree, row up +3 degrees; `KeyLayout::Pads` for kits. Octave shift lives in the keyboard layer.
- Plaits via FFI is the recommended route (not decided).
- The crate is a *sketch*: not wired into the workspace's other crates; M1 may move/rename freely. Trait objects are Rust-first; the frozen thing is the data layout.

## Challenges
Full text in `docs/modules.md` §Challenges. Short list: (1) shift is both the settings layer and a chord modifier; (2) chord → arp needs two sequencer slots, the roadmap shows one; (3) "every instrument gets a host envelope page" is false for Plaits and kits; (4) absolute strips don't fit cyclic and many-choice stepped params; (5) "row = a fourth" is 3 degrees only in 7-note scales; (6) "N params" became up to 12 across pages.

## Decisions / feedback

Ed agreed with all the recommendations (top 6 shown to him; all 15 open
questions in `docs/modules.md` taken as recommended).
