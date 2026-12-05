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

-> please up this to 8

## 2. How do you pick a track? (number keys are now pages)

- **A. cmd+1..4** (cmd is already "app-level"; macOS tab convention). Recommended.
- B. F-keys / the function row (F13 stays reserved).
- C. A TRACKS page (on 0 SONG) where 4 strips are the 4 tracks (level, and
  touch to select).
- D. Tab cycles tracks (Tab is tap tempo today).

---

Just going to write down how this works on op-1 and op-z first and use that to think about this

OP-1,

- play, stop, record
- copy, paste, split
- top-level mode buttons: synth, drum, tape and mixer
- sequencer mode
- extras: tempo, help, com, input
- shift
- T1-T4 buttons
- 1-8 buttons
- 12×2 piano roll

| mode      | T1-T4                                | 1-8                                           |
| --------- | ------------------------------------ | --------------------------------------------- |
| synth     | pages: engine, envelope, effect, lfo | preset slots                                  |
| drum      | pages: engine, envelope, effect, lfo | preset slots                                  |
| tape      | select the four tracks               | loop controls and tape tricks                 |
| mix       | mix, eq, effect, master              | fall through to tape (missed opportunity imo) |
| sequencer | nothing, falls back to pages         | falls back to pages                           |

OP-Z, midi recording. This is all from memory so probably getting details wrong.

- transport buttons
- mode buttons that are held
- 16 sequence buttons
- 12×2 piano roll

the mode buttons are held

| mode button | press 1-16                                                                                  | press piano                  |
| ----------- | ------------------------------------------------------------------------------------------- | ---------------------------- |
| none        | enable note in sequencer                                                                    | play note                    |
| pattern     | open pattern slot, multiple to chain                                                        | black keys select project    |
| instrument  | 1-4 kick, snare, hats, misc percussion, 5-8 lead, bass, pad, arp, 9-16 effects, master, etc | select engine or sample pack |
| mix         | mute the 16 tracks                                                                          | can't remember               |

### Where that leaves us

I think it's interesting how different the designs of op-1 and op-z are to work with how the tracks are stored.

Storing midi notes means that you have to couple the tracks to a particular instrument (op-z)
whereas recording audio means instruments and tracks are separate.

both op-1 and op-z workflows are different and they both work because they add limitations to keep the ui simple, but these are different limitations and can't be easily mixed. Our challenge here is to find our own point on the design space that's a good tradeoff between power, simplicity etc.

Recording audio vs midi changes the design a lot.

If we go for the midi op-z style route, then the limitation they add that 1 is always the kick, 6 is the bass etc is really useful, otherwise you are like "which track did I put the lead on again?" and digging around in visuals. of course the tradeoff is you can't have multiple patterns playing bass. But that's actually a good trade you usually don't want multiple basslines. It's also handy because you can't select arbitrary engines etc for each track, the kick track has a bank of kick samples, and each of the synth tracks has specialised modules for each.

Meanwhile on the op-1 audio recording route, just 4 un-labelled tracks. Record whatever you like to any of them. It's ok that there's only 4 because you can overdub etc, although I'd rather 8 tracks if I could choose.
The big limitation of recording audio is it's harder to add grooves, variation, fills, modulation etc on the fly. You have to record those in.

I think that the main thing I'm worrying about here is I'm really keen to have a solution that's more in the spirit of the op-1 and op-z solutions, where it's deliberately limited so that the mental model is simpler. Whereas my understanding is that some of the other looper daws like ableton and bitwig are much more configurable, but that's at the expense of having to do more setup. I might be wrong though. Really keen to hear your thoughts here.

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

Definitely want to have both midi and audio at some point. I agree a midi-like track is good for a first pass.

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
