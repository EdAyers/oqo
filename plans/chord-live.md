# Chord re-voices live (Ed nit after M4)

> **Status:** in progress. **Branch:** chord-live

## Goal
Ed: "I would like the chords module to change when I move the parameters;
currently it stays on the current chord until I retrigger the key."
When a chord param (SIZE, SUS, INV, VOICING, or ctrl/opt-free params) changes
while keys are held, `oqo-mod-chord` re-voices: Off for notes that leave the
chord, On for notes that join, untouched notes keep sounding (no retrigger of
common tones). Works with the arp downstream (arp sees the new held set).

Read: `docs/writing-modules.md` §7, `crates/oqo-mod-chord`, harness seq checks.

## Done when
- [ ] Re-voicing on param change, balanced On/Off, deterministic, no alloc.
- [ ] Test: hold a key, sweep each param, assert the sounding set matches the
      chord for the current params at each step and no stuck notes after release.
- [ ] Harness green (`just module chord`).
- [ ] Decide what happens to STRUM on re-voice (recommend: joining notes enter
      without strum); record it.

## Assumptions

## Decisions / feedback
