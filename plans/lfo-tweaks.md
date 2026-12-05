# LFO RATE detents: thirds, 3/4, smooth snap

> **Status:** done, waiting for Ed's ears. **Branch:** lfo-tweaks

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
- [x] New detents + tests; phase continuity test; harness green.
- [x] `scratch/lfo-tweaks/sweep.wav` (+ PNG) for Ed; Try it.

## Try it (for Ed)
`cargo run --release -p oqo-mod-lfo --example sweep -- scratch/lfo-tweaks` (already run), then
open `scratch/lfo-tweaks/sweep.wav` (24 s sweep 0.5->12 Hz and back at 120 BPM with a beat click,
old hard snap, 1 s gap, then smooth snap) and `sweep.png`.
Live: `just run --mod1 lfo`, aim it at something, sweep RATE.
- [ ] Do the 3/4 and 1/3 (bar) snaps feel useful and not cluttered?
- [ ] Is the glide (60 ms) quick enough / still reads as locked? `SNAP_TAU` in `lfo.rs`
      (0 = old hard jump; try 0.03 / 0.15).

## Evidence
- Detents (120 BPM Hz): 1BAR .5, 3/4 .667, 1/2 1, 1/3 1.5, 1/4 2, 1/8 4, 1/8T 6, 1/16 8,
  1/16T 12. Neighbour ratios 1.33-2x = 4.8%-11.6% of the 400x strip. At the old 12% capture
  the windows left only 1% of the strip free between 1BAR/3/4 and 1/3 vs 1/4, so capture is
  now 8% (+-1.3% of strip): >= 2.2% free between any two; coverage 23% (was 27% with 7).
- Max phase step per 64-frame cell beyond the Hz in effect, sweep through all detents up
  and down: hard jump 0.484 cycles, smooth 0.0108 cycles (test `snapping_does_not_jump_the_phase`).
  A snap lands exactly on the beat phase (`a_snap_lands_exactly_on_the_beat`).

## Assumptions
- 3/4 and 1/3 are fractions of a bar in 4/4 (3 and 4/3 beats); labels "3/4", "1/3".
- Only one glide built (exponential, tau 60 ms); the const compares against hard jump (0).
  Leaving a detent to free Hz also continues from the current phase.
- DIVS indices shifted (inserted in order, 1/8 is now 5); the view uses names.

## Decisions / feedback
