# Phase 3 (looper + motion recording): questions for Ed

> **Status:** draft by the lead, waiting for Ed. Nothing here is built.

Phase 2 is built. Phase 3 is mostly product/feel calls, so here are the open
questions, each with a recommended answer. A one-word reply per question is
enough ("yes", "B", "not sure, prototype it").

Roadmap today: tracks are loops snapped to bars, the first recording sets the
length; number keys pick a variation slot; the song is a stereo recording of
a performance; an always-on ghost recorder replaces undo; motion lanes per
param.

## 1. How many tracks?
Each track = its own full chain (2 sequencers, instrument, colour, space,
3 modulators). **Recommend 4** (OP-1, and the 4-strip world). Master glue is
shared.

## 2. How do you pick a track? (number keys are now pages)
- **A. cmd+1..4** (cmd is already "app-level"; macOS tab convention). Recommended.
- B. F-keys / the function row (F13 stays reserved).
- C. A TRACKS page (on 0 SONG) where 4 strips are the 4 tracks (level, and
  touch to select).
- D. Tab cycles tracks (Tab is tap tempo today).

## 3. Transport and record keys
Today Space is a stand-in for the trackpad click (module action). Proposal:
the **trackpad click becomes the module action** (as the contract says), which
frees Space and Return:
- **Space = play/stop**, **Return = record** on the current track (press to
  start, press to stop; the first recording sets the loop length, snapped
  to bars).
- Recording starts on the next bar (with a count-in on an empty song) or
  immediately with the first note (punch in on the bar grid, notes kept)?
  **Recommend: starts immediately, quantised to the bar it began in**, so
  the first note is never lost.

## 4. What does a track record: notes or audio?
- **A. Notes + param motion** (MIDI-like; instrument stays editable/swappable; cheap). Recommended for Phase 3.
- B. Audio (OP-1 tape; resampling, commits you).
- C. Both: notes live, with a "bounce to audio" key later.

## 5. Loop lengths
First recording sets the length in bars; later tracks may be ×2, ×4 or ½, ¼
of it (roadmap: "multi-bar or fractional power of two"). **Recommend:** a track's
length is set by its own first recording, snapped to the nearest power-of-two
multiple/fraction of track 1.

## 6. Overdub vs replace
- Notes: **overdub** by default (layers build up); hold shift+Return to
  replace? (shift is the settings layer... maybe a SETTINGS-style host page
  instead.) Recommend overdub only, plus clear-track (see 9).
- Motion: **touch mode**: a strip records only while your finger is on it,
  then playback resumes. Recommended (Ableton "touch").

## 7. Variation slots
Per track, a few variations (clip-launcher style). With number keys taken:
put them on the track picker (e.g. cmd+shift+1..4?) or defer to Phase 5.
**Recommend: defer** until looping feels right.

## 8. Ghost recorder
We already log every input to JSONL and replay is bit-exact. So the ghost
recorder can be **the input log**, plus a "rescue the last N bars into the
current track" key. Recommended: cheap and lossless.

## 9. No undo: what replaces it?
Ghost recorder rescue + **clear track** (a held key, e.g. hold Backspace 1 s
on the track). Recommend that pair.

## 10. Song recording
A key starts/stops a stereo WAV of the master (the "song is a performance").
Recommend cmd+R, files in `~/oqo-songs/` with a date name.

## 11. Screen
A tape/loop view (playhead around a loop per track) on the SONG page, and a
small loop position indicator in the header everywhere. Recommend; Ed judges
the look.
