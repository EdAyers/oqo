# Phase 3 (looper + motion recording): design

> **Status:** v0 design agreed; building (tracks + songrec, then looper). Everything
> here is a first guess to play with and rejig; nothing is meant to lock in.
> Ed's raw answers are in git history (commit "docs(looper): Ed's answers
> (round 3, raw)").

## Principles (Ed)

- **Deliberately limited, OP-1/OP-Z spirit.** Few concepts, simple mental
  model, no Ableton/Bitwig-style setup. Unify OP-1 (audio, tape) and OP-Z
  (sequencing, fixed roles).
- **Performance actions are fast and predictable:** one key or one key-chord,
  minimal state to keep in your head, no arrow-key menu scrolling.
- **Key-chords follow a grammar:** each modifier means one kind of thing
  everywhere (as OP-Z's held mode keys do), holding a modifier shows a guide
  on screen, and things are always referenced the same way (tracks are always
  F-keys, never number keys).
- **Find the design by playing.** Build thin slices; don't design ourselves
  into a corner. Concretely: track roles, key bindings and lane counts are
  tables, not code paths (see "Keeping options open").
- **Pitched sequencing is deterministic.** Randomness is a choice you make
  once (pick a random arp pattern), then it repeats exactly. Explicitly random
  tools (a tombola) are the exception.

## v0 design

### Tracks

8 tracks + a master, each selected by an F-key. A track is a full chain
(2 sequencers, instrument, colour, space, 3 modulators) plus a MIX page.

| key | track  | kind (v0)               | later                                                  |
| --- | ------ | ----------------------- | ------------------------------------------------------ |
| F1  | DRUMS  | notes (a synth for now) | kits, chops, loop chopper engines; several mixer lanes |
| F2  | PERC   | notes                   | maybe a second drum track instead                      |
| F3  | BASS   | notes                   |                                                        |
| F4  | CHORDS | notes, chord seq        |                                                        |
| F5  | LEAD   | notes                   |                                                        |
| F6  | ARP    | notes, arp seq          |                                                        |
| F7  | TAPE 1 | notes for now           | audio                                                  |
| F8  | TAPE 2 | notes for now           | audio                                                  |
| F12 | MASTER | glue, SONG, mixer       | song recording screen                                  |

F9–F11 are left free.

### Navigation

- **F-key = go to that track.** Its pages stay on the number keys as now:
  1 shape, 2 play, 3 instrument, 4 ENV, 5 colour, 6 space, 7–9 modulators,
  **0 MIX** (new). Pressing the number again opens the picker, shift+number
  the shift layer: both unchanged.
- **F12 MASTER pages:** 1 SONG (tempo, key, scale), 2 GLUE, 3 LEVELS F1–F4,
  4 LEVELS F5–F8. So SONG moves off 0 and glue off shift+0.
- Each track remembers which page you were on.
- **Modifier grammar v0:**
  - shift = the other layer of the same thing (SETTINGS, ROUTING): as now.
  - option = mix. Holding option shows the 8 tracks' mute/solo state;
    option+F = mute, option+shift+F = solo.
  - cmd = patterns/slots (reserved for later), plus app keys (cmd-Q, cmd-R).
  - ctrl = unassigned (chord modifiers dropped, see Answered 1).

### Mixer

Both of Ed's options, because they're the same host params seen two ways
(like the modulation target's shortcut + picker): a per-track **0 MIX** page
(LEVEL, PAN, LOW, HIGH; sends later) and the F12 LEVELS pages (4 tracks
per page = 4 strips).

### Transport and recording

- **Space** = play/stop. The trackpad click is the module action; Space stops
  being its alias.
- **Return** (tap) = record on/off on the current track. Recording starts at
  once, aligned to the bar it began in, so the first note is never lost.
  If stopped, Return also starts the transport.
- **Loop length:** each track's first recording sets its length: the nearest
  of 1, 2, 4, 8, 16 bars (no fractions).
- **Overdub** on later passes. Played timing is kept raw; only loop edges snap.
- **What's recorded:** the performance (keys before the sequencers, strip
  motion, clicks), timed in beats so tempo changes keep it in time. Playback
  runs it through the track's chain, so swapping a synth or changing chord
  TYPE re-voices it. Strips record in touch mode (only while touched).
- **Erase:** hold Backspace and whatever the playhead passes is erased (notes
  and motion); hold it for a full loop and the track is clear. With note keys
  held too, only those notes are erased. shift+Backspace clears the track at
  once.
- **Rescue:** a key puts the last N bars of what you played (from the
  always-on input log) into the current track. That's the undo.
- **Song recording:** cmd+R toggles a stereo WAV of the master to
  `~/oqo-songs/<date>.wav`. A red header indicator shows while it's on; the
  F12 master page shows it too (OP-1 has a dedicated recording screen).
- **Screen:** the loop position in the header everywhere, and a loop per
  track on the master page. A first stab to iterate on.

### Keeping options open

- **Track roles are a table** (name, kind, default chain, picker filter, lane
  count), so adding a second drum track or making F1–F8 configurable later is
  a data change.
- **A track produces lanes; the mixer mixes lanes** (Ed's idea). v0 tracks
  have one lane each; a drum track can later produce kick/snare/hats lanes
  for group mutes without a "group" concept.
- **A track holds a list of clips with one playing** (v0: always one). That
  leaves room for patterns, alts, fills and takes.
- **Recordings are performance events in beats**, the same events as the
  input log, so takes, rescue, bounce-to-audio and "unbounce" are all
  operations on the same data.

## Later (shelved, with Ed's ideas)

- **Drums:** alts, fills and variations derived from one 4-bar pattern. Many
  drum tracks vs one track with lanes (lean: lanes). Design with Ed.
- **Takes instead of overdub:** keep every attempt, pick the best later. The
  ghost recorder already keeps every pass, so this is "only" UX.
- **Patterns, alts, chaining:** start by writing down the stories we want
  (e.g. "drop to just drums for 4 bars", "fill into the chorus").
- **Audio / tape tracks**, bouncing, "unbounce".
- **Configurable F1–F8 roles.**
- Sends / send effects, EQ detail.

## Answered (round 4)

1. **Chord modifiers:** drop ctrl/opt on note keys for now (the chord's TYPE
   strip already covers 7ths and sus). Ed wants a separate track later for a
   chord *language* of multiple key presses (only one chord plays at a time,
   so held keys can mean augmentations, inversions...). So ctrl has no v0 job.
2. **Return while stopped** starts the transport and records, no count-in.
   Arming (wait for the first key, or input above a threshold) and count-in
   come later.
3. **Loop lengths are 1, 2, 4, 8 or 16 bars**, the nearest to what you
   recorded, for every track (no fractions of a bar: play it twice in the
   bar instead). Ed's usual: drums 1 bar (plus variations/fills), bass and
   melody 2 or 4. All lengths divide 16, so everything realigns.

## Reference: how OP-1 and OP-Z do it (Ed, from memory)

**OP-1:** play/stop/record; copy/paste/split; mode buttons synth, drum, tape,
mixer; sequencer mode; extras tempo/help/com/input; shift; T1–T4; 1–8; a
12×2 piano.

| mode      | T1-T4                                | 1-8                                           |
| --------- | ------------------------------------ | --------------------------------------------- |
| synth     | pages: engine, envelope, effect, lfo | preset slots                                  |
| drum      | pages: engine, envelope, effect, lfo | preset slots                                  |
| tape      | select the four tracks               | loop controls and tape tricks                 |
| mix       | mix, eq, effect, master              | fall through to tape (missed opportunity imo) |
| sequencer | nothing, falls back to pages         | falls back to pages                           |

**OP-Z** (MIDI recording): transport, held mode buttons, 16 sequence buttons,
a 12×2 piano.

| mode button | press 1-16                                                                                  | press piano                  |
| ----------- | ------------------------------------------------------------------------------------------- | ---------------------------- |
| none        | enable note in sequencer                                                                    | play note                    |
| pattern     | open pattern slot, multiple to chain                                                        | black keys select project    |
| instrument  | 1-4 kick, snare, hats, misc percussion, 5-8 lead, bass, pad, arp, 9-16 effects, master, etc | select engine or sample pack |
| mix         | mute the 16 tracks                                                                          | can't remember               |

Ed: "I'm really keen to have a solution that's more in the spirit of the op-1
and op-z solutions, where it's deliberately limited so that the mental model
is simpler. Whereas my understanding is that some of the other looper daws
like ableton and bitwig are much more configurable, but that's at the expense
of having to do more setup."
