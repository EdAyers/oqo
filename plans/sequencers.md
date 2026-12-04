# Sequencer kind (Phase 2, M4)

> **Status:** in progress. **Branch:** sequencers

## Goal
Notes become scale-aware events that flow through two fixed sequencer slots
before the instrument: `keys → shape seq → play seq → instrument`. First
modules: chord mode (shape) and an arpeggiator (play), chained. Plus the
clock they need. After this, Ed can play chords and arps in key.

Read: `docs/modules.md` (kinds §2, notes §5, sequencer fit tests §13.4/13.5,
tombola §13.8, amendments incl. 10 on actions), `docs/writing-modules.md`,
`crates/oqo-module/tests/fit.rs` (chord→arp already runs through the trait),
`crates/oqo-engine`, `crates/oqo` (session/ui), `crates/oqo-harness`,
roadmap "Keyboard", "Signal model", "Timing", "Creative assistance rule".

## Scope
- **Clock/transport in the engine:** sample-accurate tempo + beat position,
  one master clock (roadmap Timing). Sequencers get musical time from the
  host. Tempo is a host param (start 120 BPM); decide how Ed sets it (strip
  on a host page, tap tempo, both) and record the call. Beat pulse on the
  screen edge (roadmap Screen) if cheap.
- **Scale:** global key + scale as host settings (major, minor, dorian,
  pentatonics, chromatic at least); grid emits scale degrees, the engine
  resolves pitch. Decide where key/scale are set (a host page reached like
  SETTINGS) and record it. Grid row interval per contract open question 7.
- **Sequencer hosting:** two slots per track, run on the audio thread
  (sample-accurate, no allocation), each with its own engine page(s) in the
  page ring; ctrl/opt as note modifiers reach sequencers (contract). Empty
  slot = pass-through. Temporary way to choose slot modules (a key or CLI
  flag; the real picker is M7).
- **Modules:** `oqo-mod-chord` (degree → diatonic chord; ctrl/opt add
  7th/sus/inversion; params e.g. voicing, spread, inversion, strum) and
  `oqo-mod-arp` (rate synced to the clock, pattern up/down/updown/random with
  per-track seed, octaves, gate). Both with views (telemetry).
- **Authoring:** `just new-module --kind sequencer` template; harness checks
  for sequencers (balanced on/off, no stuck notes after all keys up, timing on
  the clock grid, determinism from seed, no allocation, view PNG); docs
  updated so a fresh agent could write the tombola from the doc.
- **Replay:** fixture log with chords + arp; tests assert notes land on the
  beat grid and replay is deterministic.

## Out of scope
Looping/recording (Phase 3), modulation (M5), effects (M6), picker (M7).

## Done when
- [ ] `just run --module saw` (+ slot selection) plays chord → arp in key,
      synced to the clock; replay → WAV + PNG looked at.
- [ ] Harness covers sequencers; each new check bites on a broken module.
- [ ] Template + doc for sequencers.
- [ ] Contract changes proposed (lead folds into docs/modules.md).
- [ ] Try it checklist for Ed (with the taste calls you made, so he can overrule).

## Try it (for Ed)
(fill in)

## Assumptions

## Contract changes

## Decisions / feedback
