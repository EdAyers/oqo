# LFO RATE detents: thirds, 3/4, smooth snap

> **Status:** in progress. **Branch:** lfo-tweaks

## Goal
Ed likes RATE snapping to bar fractions. (1) "It would be great to have
thirds and 3/4 as a fraction too, if it doesn't make the snaps too
cluttered." (2) "On a snap, the phase sounds and looks like it jumps; a
better experience might be a quick interpolation to the snap point; needs
experimentation (low priority)."

Read: AGENTS.md, `plans/four-params.md`, `docs/writing-modules.md`
(modulator section, detents), `crates/oqo-mod-lfo`, harness modulator checks.

## Scope
- Add triplet-ish / dotted fractions (e.g. 1/3 bar, 3/4 bar, and check the
  existing 1/8T,1/16T) without clutter: measure the gap between neighbouring
  detents on the log strip and the capture width; shrink capture or drop a
  detent if they crowd. Record the final list and why.
- Smooth snap: when RATE locks to a detent the phase must not jump. Options:
  slew the phase to the beat-locked phase over ~a cycle / a fixed time,
  or lock frequency first and drift phase in. Build the best one (maybe two
  behind a const for Ed to compare), measure the max phase step per cell
  before/after, and render a WAV of a sweep through detents for Ed.
- Keep determinism, split independence, no allocation (harness green).
- Only touch `crates/oqo-mod-lfo` (and its plan/docs paragraph). A parallel
  worker (`ux`) is adding detent labels/haptics in the app.

## Done when
- [ ] New detents + tests; phase continuity test; harness green.
- [ ] `scratch/lfo-tweaks/sweep.wav` (+ PNG) for Ed; Try it.

## Try it (for Ed)

## Assumptions

## Decisions / feedback
