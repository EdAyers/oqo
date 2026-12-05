# Modulation (Phase 2, M5)

> **Status:** in progress. **Branch:** modulation

## Goal
Modulators (a module kind producing a control signal) with host-owned
routing, so Ed can make a wobble bass (LFO → cutoff, then motion-record the
LFO rate later) and aim modulation at anything on the track.

Read: `plans/roadmap.md` "Modulation: motion recording" (the design agreed
with Ed, **authoritative where docs/modules.md differs**), `docs/modules.md`
(§2 kinds, §3 param pipeline, modulation table, §4 pages, all amendments),
`docs/writing-modules.md`, `crates/oqo-engine`, `crates/oqo` (session, ui,
host_stage), `crates/oqo-harness`, `docs/inspiration/op-1.md` (LFO notes).

## Design (agreed with Ed)
- Up to 3 modulator slots per track. A modulator module owns all 4 of its
  strips (e.g. LFO: RATE (free + synced divisions), SHAPE, PHASE/SKEW, ...).
- **ROUTING** = host page on the shift layer of each modulator page (like
  SETTINGS on ENV): TARGET, DEPTH (bipolar), maybe polarity / retrigger.
  TARGET and DEPTH are host params (recordable, randomisable).
- Targets: any modulatable param on the track (instrument, ENV, sequencer
  slots, later fx). Modulators can't target modulators (no cycles) unless you
  find a cheap safe rule (e.g. only lower-numbered): record the call.
- Shortcut: hold 1/2/3 + touch any strip → modulator 1/2/3 targets that
  param; land on its ROUTING page to set depth. Empty slot: shortcut fills
  it with the default LFO.
- Picker: touching TARGET opens a 2D map of the track on the stage
  (columns = modules in signal order, rows = params). Trackpad is absolute
  over the map while open, lift selects, the highlighted target previews
  live, a key picks a random target. Build also a simple page-ordered
  one-strip list as the comparison variant (flag or setting), so Ed can pick.
- Screen: a modulated strip shows its live value moving around the base
  (base stays where the finger put it).

## Scope
- Engine: modulator slots, evaluation once per 64-frame cell (split-
  independent like amendment 5), base + Σ depth × m, clamp/wrap per param
  type (contract table), no allocation; telemetry for live values.
- Modules: `oqo-mod-lfo` (synced to the clock, shapes incl. S&H/random with
  per-track seed), view. Optionally `oqo-mod-random` if cheap.
- Authoring: `just new-module x --kind modulator` template, harness checks
  for modulators (range, NaN, determinism, chunks, realtime, cpu, view),
  each biting on a broken module; doc section.
- Replay fixture: wobble bass built via the shortcut; test asserts cutoff
  wobbles at the LFO rate (measure it from the rendered audio, explain the
  number).

## Out of scope
Effects (M6), picker for modules (M7), per-voice modulation (don't rule it
out), motion recording itself (Phase 3).

## Done when
- [ ] Wobble bass in `just run` via shortcut and via picker; replay → WAV +
      PNG looked at (incl. the 2D picker and a moving modulated strip).
- [ ] Harness covers modulators; template + doc.
- [ ] Contract changes proposed (lead folds in).
- [ ] Try it for Ed with his three tasks: make a wobble bass; find a
      modulation you didn't plan; re-aim LFO 2 mid-performance. Plus 2D map
      vs list.

## Try it (for Ed)
(fill in)

## Assumptions

## Contract changes

## Decisions / feedback
