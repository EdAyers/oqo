# Module contract (Phase 2, M0)

> **Status:** in progress. **Branch:** module-contract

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
- [ ] `docs/modules.md` written, summary first.
- [ ] All 8 fit-test modules sketched, friction recorded.
- [ ] Open questions + recommendations listed.
- [ ] `just check` passes (if you add a types crate).

## Try it (for Ed)
Read `docs/modules.md` (summary + fit test). Checklist: (fill in)

## Assumptions

## Challenges

## Decisions / feedback
