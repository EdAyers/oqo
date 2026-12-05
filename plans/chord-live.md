# Chord re-voices live (Ed nit after M4)

> **Status:** done, ready to merge. **Branch:** chord-live

## Goal
Ed: "I would like the chords module to change when I move the parameters;
currently it stays on the current chord until I retrigger the key."
When a chord param (SIZE, SUS, INV, VOICING, or ctrl/opt-free params) changes
while keys are held, `oqo-mod-chord` re-voices: Off for notes that leave the
chord, On for notes that join, untouched notes keep sounding (no retrigger of
common tones). Works with the arp downstream (arp sees the new held set).

Read: `docs/writing-modules.md` §7, `crates/oqo-mod-chord`, harness seq checks.

## Done when
- [x] Re-voicing on param change, balanced On/Off, deterministic, no alloc.
- [x] Test: hold a key, sweep each param, assert the sounding set matches the
      chord for the current params at each step and no stuck notes after release.
- [x] Harness green (`just module chord`).
- [x] Decide what happens to STRUM on re-voice (recommend: joining notes enter
      without strum); record it.

## Assumptions
- Re-voice runs at block start when SIZE/SUS/INV/VOICING changed (compared per held key); ctrl/opt stay fixed per key as pressed.
- Joining notes enter at block start with no strum (STRUM only shapes a fresh key press). A strum note still waiting that leaves the chord is cancelled; one staying keeps its time.
- Child ids are slots (0..16) per key, not chord positions, so a common tone keeps its id when its position shifts. Joiners take a free slot.
- `tel::CHORDS` increments on re-voice so the view refreshes.

## Decisions / feedback
