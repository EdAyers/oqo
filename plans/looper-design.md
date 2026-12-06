# Phase 3 (looper + motion recording): design

> **Status:** in discussion with Ed. Nothing built. Decided items are marked;
> everything else is a proposal.

## Decided (Ed)

- **8 tracks.**
- **Notes-like (MIDI-ish) tracks first; audio tracks too, later.** Both must
  fit the design from day one.
- **Deliberately limited, OP-1/OP-Z spirit:** a simple mental model beats
  configurability. No Ableton/Bitwig-style setup.
- **Two kinds of track with fixed roles** (notes tracks OP-Z style, tape
  tracks OP-1 style): the right kind of split. Exact roles still open.
- **One drum track**, not one per drum part. Samplers (vocal chops) and a
  Dr. Rex loop chopper are probably drum-track engines rather than tracks.
  **Drums are deliberately undesigned:** Ed wants lots of alts, fills and
  variations derived quickly from one 4-bar pattern, which will shape what a
  drum track records. Don't lock that in before designing it with Ed. Known
  need: muting groups _within_ the drum track (kick / snare / hats...) in
  the mix. -> on reflection makes me wonder if we should reopen this decision and have a few drum tracks each with the different group, that avoids needing the concept of a group, just tracks. biasing towards very few concepts is good. But also we have a lot more keys than an op-z per track, so we can fit an entire kit on one track. It's a tricky one. The other idea is just to split the concept of a track from the number of mixer lanes the track produces -- that sounds very promising.
- **Sequencing of pitched material is deterministic.** Randomness is a
  choice you make (pick a random arp pattern), and then it repeats exactly.
  The exception is explicitly random tools (a tombola).
- **F1–F8 select tracks** (F1 drums ... F8 tape), **number keys stay the
  module pages of the current track.** F9 = mixer, with subpages of 4 tracks
  for level, EQ etc. (designed later; 8 trackpad lanes is too fiddly). F-keys work
  without fn because Ed's Mac sends F1–F12 as standard function keys (media
  needs fn), so no capture spike is needed. Without that setting oqo would
  only get media keys; oqo should say so on screen rather than fail silently.
  -> exactly what each track's role is should be hard-coded to start with, but done in such a way where it's easy to change later (eg add more drum tracks).
  -> possibly we can configure each of the F1-F8 tracks later but not for the first version.
- **Unify OP-1 and OP-Z:** both direct audio and sequencing, in one model.
- **Keep options open; find the design by playing.** Paper design only goes
  so far: build thin, playable slices and let feel decide. -> try not to design in such a way that we are locked in to that decision

## The core question: where do we sit between OP-1 and OP-Z?

(Ed's analysis, condensed. His full OP-1/OP-Z notes are under Reference.)

- **Recording notes couples a track to its instrument** (OP-Z). Fixed track
  roles (1 = kick, 6 = bass...) make that a strength: you never wonder where
  the lead is, and each track gets curated engines. The cost is one bassline,
  and that's usually fine.
- **Recording audio decouples tracks from instruments** (OP-1 tape). Four
  unlabelled tracks: record anything anywhere, overdub. The cost is that
  grooves, variation, fills and modulation have to be played in, not changed
  later.
- Each works because of _its_ limits, and their limits don't mix. We need our
  own point.

### Unifying idea (lead, for discussion)

Every track records _you_; audio is a frozen render of it. Notes tracks
record keys, strip motion and clicks and play them back through their chain
(editable). Tape tracks record audio (master, a track, later mic) and commit
you. Bouncing a notes track to tape is rendering it, and since replay is
exact a tape clip can keep the performance it came from ("unbounce").
For drums: if a hit carries its group (kick/snare/hats...), group mutes and
later variation logic (fills, density, shifts applied at playback) stay
possible without designing them now.

### First slice to build (once Ed has answered)

Looper v0: F1–F8 tracks (full chains, pages on 1–0), Space play/stop,
Return record, first recording sets the loop length (bars), overdub, hold
Backspace to clear, playhead in the header, records the performance. No
tape, no drums yet (F1 is a synth track for now).

### Lead's proposal (for discussion)

**Two kinds of track, with fixed roles:**

| keys | role        | kind          | picker offers                                        |
| ---- | ----------- | ------------- | ---------------------------------------------------- |
| 1    | DRUMS       | notes         | kits (a kit across the letter keys, OP-1 drum style) |
| 2    | PERC        | notes         | kits / one-shots                                     |
| 3    | BASS        | notes         | mono-leaning synths                                  |
| 4    | CHORDS      | notes         | poly synths, chord seq default                       |
| 5    | LEAD        | notes         | synths                                               |
| 6    | ARP/TEXTURE | notes         | synths, arp seq default                              |
| 7, 8 | TAPE        | audio (later) | input: master, a track, or (later) mic               |

- Notes tracks are OP-Z: the role says what it is, the picker is curated by
  role, the screen can label it. Tape tracks are OP-1: unlabelled,
  record-anything, the escape valve, and where resampling/bouncing lives.
  Until audio exists, 7 and 8 are free notes tracks.
- A **notes track records the performance, not the output**: keys before the
  sequencers, strip motion, clicks. On playback that goes through the track's
  sequencers and instrument again, so changing the chord TYPE or swapping the
  synth re-voices what you recorded. That is the editable OP-Z half, almost
  free with our record/replay.
- Open sub-question: should the generative parts (arp RANDOM, later Grids)
  re-roll each loop pass (alive) or repeat exactly (seeded per recording)?
  Lean: repeat, with a per-track "re-roll" action.

## Open questions

### Track selection (number keys are pages now)

Options: **cmd+1..8** (lean); a held "track" key + 1..8 (OP-Z held modes:
the held key _is_ the state, so nothing is hidden); option+1..8. While held,
the screen shows the 8 tracks (overview/mixer).

-> I think figuring out exactly how navigation works is going to require some iteration. But my first suggestion is:

We have two sets of numbers: F1-F12 and the numbers 1234567890.
I think the right move is to dedicate one of these ranges to selecting tracks, and the F-keys seem right because they are at the top. The numbers sit below and navigate to pages within the track. I can be convinced otherwise though.

- visit the track -- go to its parameter pages
- mute the track
- solo the track

There's another dimension that we need to worry about soon too which is storing loop/pattern slots.
How this works is also going to be interconnected to how to do alts and pattern chaining.

Ok I got a bit stuck trying to think through exactly what the right navigation system should be, I have some desiderata in my head, but I'm realising that
the best way is to try out different designs and feel whichever is best to perform with.

- things done during a live performance need to be fast (ideally a single button press or key-chord) and predictable (minimal state to keep in head).
  ie no scrolling through menus with arrow keys.
- making heavy use of key chords (eg cmd+shift+3) is good because it's fast, but there needs to be visual guides when holding the modifier keys, and the modifier keys need to follow some rules (eg like in op-z where the modifier keys are things like 'pattern', 'mix'. We need to come up with a similar mapping for the mac's keys so that eg cmd is always about selecting a pattern). And consistency about how things are referenced, eg tracks are always referenced with the F keys never
  the number keys.
- but at the end of the day, there will be a navigation design that just 'feels right' and that's going to be hard to predict in advance, so it's better just to throw something down first and be ready to rejig it later.

### Mixer

8 levels: an 8-lane trackpad page (lanes ~15 mm, fingers 7–9 mm) on a held
key or on 0 SONG? Mute/solo?

->

- have a special mixer 'track' under F12? with different pages for levels, eq sendfx etc?
- each track just has a page at the end called 'mix' with master level, eq, sendfx?
- both of the above?

### Transport and record

Space = play/stop, Return = record on the current track (the click is now
the action; Space is only its alias). First recording sets the loop length,
snapped to bars. Start recording immediately, quantised to the bar it began
in, so the first note is never lost.

-> sounds good! please have tapping record will enter record mode (ie not only record while holding Return key)

### Loop lengths

Each track's length is set by its own first recording, snapped to a power of
two times or a fraction of track 1 (polymeter for free).

-> yes :)

### Timing

Keep played timing raw (feel); only loop edges snap to bars. Optional
quantise later.

-> sounds good

### Overdub, replace, edit without a piano roll

- Notes overdub by default.
- **Erase by playing:** hold an erase key and the notes you hold are removed
  as the playhead passes (Circuit/Elektron style). Keyboard-native, no
  pointer needed.
- Motion records in touch mode: only while a finger is on the strip.
- Clear track: hold Backspace for 1 s.

->

overdub by default
holding backspace erases. to clear the track hold backspace for the loop duration (no 1s timer). Or shift backspace?

Another idea here is instead of overdubbing, it records a different take of the same pattern.
Often it will take a few attempts to get the right recording of the pattern, and it's nice to keep all of them and then pick the best one later.
Although I think getting the ux right here feels difficult so maybe shelf this idea for now. Linked to variations idea below

### Variations / patterns

OP-Z patterns vs OP-1 one tape. Defer until looping feels right.

--> yeah I think defer this. when we tackle this its worth writing down a list of stories that we want to enable with variants/fills etc.

### Ghost recorder (replaces undo)

The input log _is_ the ghost recorder (replay is bit-exact). Add a rescue key:
"put the last N bars into the current track".

-> sounds good

### Song recording

A key starts/stops a stereo WAV of the master (the song is a performance).
cmd+R, saved to `~/oqo-songs/<date>.wav`.

-> sounds good. In op-1 there is a special top-level screen where recording is enabled.

### Screen

A loop view per track (playhead going round) on SONG, plus a small loop
position in the header everywhere. Ed judges the look.

-> yeah I think this is something that will need iteration so let's get something down first and take it from there <3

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
