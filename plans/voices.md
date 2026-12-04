# Envelope page + voice modes (Phase 2, M3)

> **Status:** in progress. **Branch:** voices

## Goal
Every `Voiced` instrument with `EnvPolicy::Host` gets the host ENV page
(A D S R on the 4 strips), and shift turns it into the SETTINGS page with
the technical params Ed asked for (OP-1's envelope page + shift). The host
implements the voice modes, so every module gets them for free.

Read: `docs/modules.md` (pages §4, voices §6, amendments), `docs/writing-modules.md`,
`plans/engine.md`, `plans/authoring.md`, `crates/oqo-engine`, `crates/oqo`
(session/ui), `crates/oqo-harness`. Roadmap "Keyboard" (shift = settings
only, ←/→ pages, shift+←/→ host pages) and "Module contract".

## Scope
- **ENV page:** A, D, S, R as host params with sensible curves (ms → s,
  exponential time), shared screen showing the ADSR shape with a live dot
  per voice (telemetry). M1 put an extra filter-amount param on ENV for SAW:
  decide whether that belongs on SAW's engine page instead (contract: ENV is
  host-owned and the same for every module) and record the call.
- **SETTINGS (shift on the ENV page, or shift+←/→ per the contract):**
  voice mode (poly / mono / legato), glide time, voice count (1–8 or 16),
  bend range (unwired, per contract open question 6), maybe velocity
  sensitivity if cheap. Stepped params use relative strips + haptic step per
  contract.
- **Host voice modes:** poly with stealing (oldest / quietest: pick one and
  record why); mono with last-note priority and note memory (releasing the
  top key returns to the still-held one); legato (no envelope retrigger when
  overlapping); glide (portamento through `pitch` ramps; exact, split-
  independent like amendment 5).
- **`EnvPolicy::Own` modules:** no ENV page; SETTINGS minus what doesn't
  apply (contract challenge 3).
- **Harness:** extend it so every module is checked in mono/legato/glide too
  (no hanging voices, no clicks on steal/retrigger: measure discontinuities),
  and add engine tests for note memory, legato and glide timing.
- **Clicks on steal:** voice stealing must fade the stolen voice quickly
  (a few ms) rather than cut it; measure with a click detector in the
  harness (max sample-to-sample jump vs a reference).

## Out of scope
Modulation of ADSR (M5: but ENV values are ordinary host params, so keep
them targetable), sequencers (M4), picker (M7).

## Done when
- [ ] ENV + SETTINGS pages work in `just run` for saw and fm; replay → PNG
      looked at for both pages.
- [ ] Poly/mono/legato/glide implemented in the host with tests (note memory,
      legato no-retrigger, glide reaches target at the set time, split-
      independence holds).
- [ ] Harness runs every module through the voice modes; click detector
      bites on a deliberately hard-cut steal (test).
- [ ] docs: proposed contract wording under "Contract changes"; writing-
      modules doc updated if module authors are affected (ideally not).
- [ ] Try it checklist for Ed.

## Try it (for Ed)
(fill in)

## Assumptions

## Contract changes

## Decisions / feedback
