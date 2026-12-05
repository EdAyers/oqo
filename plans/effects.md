# Effect slots + click-free swaps (Phase 2, M6)

> **Status:** in progress. **Branch:** effects

## Goal
Each track gets its effect slots (contract: **colour** then **space**, and
the master a **glue** slot), and modules can be swapped live without clicks
or audio-thread frees. This is what the picker (M7) will stand on.

Read: AGENTS.md, docs/methodology.md, `docs/modules.md` (§2 kinds + signal
path, effect slot property, §9-10 swaps / `Command::Swap`, amendment 7:
**Swap must not free on the audio thread**, M4 item 9: force-release a
sequencer slot's sounding notes on swap, M5 amendments), roadmap
"Modulation" and "Signal model", `docs/writing-modules.md`,
`crates/oqo-engine`, `crates/oqo`, `crates/oqo-harness`, `crates/oqo-modules`.

## Scope
- **Engine:** colour + space slots per track, glue on master; stereo planar
  f32 from the instrument on (the instrument may be mono → host spreads);
  empty slot = bypass, bit-identical to today. Effect params are host-
  smoothed, split-independent (amendment 5), and **targets for modulators**
  (they must appear in the 2D map). Tails: an effect keeps processing after
  notes stop (delay/reverb tails) and reports silence so the host can idle it.
- **Swaps (all slot kinds):** `Command::Swap` builds off-thread, ~20 ms
  equal-power crossfade for instrument/effects, force-release for sequencer
  slots (M4 item 9), lerp for modulators. Old instance goes back via
  `Reply::Retired` and is dropped on the control thread: no free on the audio
  thread (prove with the counting allocator). Params carried across where ids
  match; held notes carried for instruments. Live swap of the instrument too.
- **Temporary selection** until M7: a key cycles the module in the current
  page's slot (pick a free key; record it), plus CLI flags. Ed has asked for
  windowed keys-only; no pointer.
- **Modules** (one engine page of ≤4 params each: Ed's new rule, see
  below): `oqo-mod-drive` (colour: saturation/fold), `oqo-mod-delay`
  (space: TIME stepped divisions synced to clock + FINE? or a single time
  param with tempo detents like the LFO rate redesign, FEEDBACK, MIX/TONE),
  `oqo-mod-glue` (master: a gentle bus compressor/limiter). Reverb only if
  cheap; otherwise a TODO.
- **Authoring:** effect template (`just new-module x --kind effect`), harness
  checks for effects (bypass at mix 0 if it has one, no NaN/denormal, tail
  decays, chunks, realtime, cpu, latency 0, view PNG), each biting on a broken
  module; doc section.
- **Ed's rule (decided now):** every module has exactly **one engine page of
  ≤4 params**. A parallel worker (branch `four-params`) is enforcing it in
  `oqo-module` validate and trimming saw/lfo/chord; don't touch those module
  crates or the validate function; just make your new modules comply.

## Done when
- [ ] Effects in `just run` via flags and the temporary cycle key; replay
      → WAV + PNG looked at; delay tail synced to tempo measured from audio.
- [ ] Live swaps for every slot kind are click-free (click detector) and free
      nothing on the audio thread (test).
- [ ] Effect params targetable from the 2D map (test: LFO → delay feedback).
- [ ] Harness + template + doc for effects.
- [ ] Contract changes proposed; Try it for Ed.

## Try it (for Ed)

## Assumptions

## Contract changes

## Decisions / feedback
