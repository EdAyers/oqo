# Sequencer kind (Phase 2, M4)

> **Status:** done, Ed played it.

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
- [x] `just run --module saw --shape chord --play arp` plays chord → arp in key,
      synced to the clock; replay → WAV + PNG looked at (live run: Ed, see Try it).
- [x] Harness covers sequencers; each new check bites on a broken module (`tests/broken_seq.rs`).
- [x] Template (`just new-module x --kind sequencer`) + doc (writing-modules.md §7).
- [x] Contract changes proposed (below; lead folds into docs/modules.md).
- [x] Try it checklist for Ed (with the taste calls you made, so he can overrule).

## Try it (for Ed)

```
just run --module saw --shape chord --play arp --vol 0.1
```
(`--shape chord` alone = chords on the saw; `--play arp` alone = arp on single keys;
`--module fm` works too.) Judge by ear and hand:

1. **Hold Z**: a C-minor triad arpeggiated at 1/16, 120 BPM, locked to the beat; the screen
   edge pulses on the beat. Add keys: they join the pool. Release all: it stops, no stuck notes.
2. **←/→** through the pages: SAW, ENV, **CHORD** (SIZE SUS INV VOICING), **PLAY** (STRUM),
   **ARP** (RATE PATTERN GATE OCTS). Do the defaults sound good? Is RATE (6 zones) / PATTERN
   comfortable as absolute strips?
3. **ctrl+key / opt+key**: a 7th / a sus4 for that key only (chord mode). Both: 7sus4.
4. **Space** on the ARP page = the trackpad click stand-in: **LATCH** (keep the notes after you
   let go; a new gesture replaces them; Space again releases).
5. **shift+→** (ENV, shown as SETTINGS while shift is held), **shift+→ again** = **SONG**:
   TEMPO strip (40-240, whole BPM), KEY (12, relative strip), SCALE (8 zones: major, minor,
   dorian, lydian, mixolydian, maj pent, min pent, chromatic). **Tab** x4 = tap tempo. Turn the
   arp on while changing the tempo: it should follow with no hiccup. Change KEY/SCALE while holding:
   new notes are in the new key.
6. Feel: first note after pressing a key waits for the next 1/16 step (<= 125 ms at 120 BPM);
   a key exactly on a step plays at once. Too laggy? (see Assumptions: "arp starts on the grid").

Taste calls to overrule (all in Assumptions): tempo UX (strip + tap), SONG page placement,
defaults (120 BPM, C minor, 1/16, UP, gate 60%), grid row interval (+3 degrees in every scale),
Space/Tab as stand-ins, ctrl=7th / opt=sus4, STRUM = whole-roll time.

Headless equivalents (what I looked at): `just replay crates/oqo/tests/fixtures/sequencers.jsonl
--shape chord --play arp --wav scratch/seq.wav --png-dir scratch/seqf --size 1280x720 --png-every 0.75`
and `just module chord` / `just module arp` (PNGs + demo.wav in `scratch/modules/<id>/`).

## Evidence
- `just check`: all green (167 tests), each commit.
- `crates/oqo/tests/sequencers.rs`: replays the chord > arp fixture (153 events, 9.3 s, tempo
  120 > 140 by strip drag, latch on/off, ctrl key): >30 arp notes all within 1.5 samples of the 1/16
  grid (beat computed from the TEMPO commands sent), first at sample 0 (key on a grid point),
  1/16 gaps = 6000 samples, 1/8 gaps = 12000 then shorter after the tempo change; every On has its
  Off; the latch keeps the arp running after the key is up until the second click; ctrl+X gives
  1 3 5 7; audio and notes identical for callbacks of 1/64/256/1000 frames; peak 0.30, no NaN.
- `crates/oqo-engine/tests/sequencers.rs`: pass-through is bit-identical; chained slots keep their
  samples; a metronome fires at exactly 0/24000/48000/67200/86400 through a 120 > 150 BPM change
  and within 1 sample of k x 29690.7 at 97 BPM; no alloc; split/callback independent.
- Harness: `just module chord|arp` pass all 9 checks; every check bites on a broken module.
- PNGs looked at: `scratch/seqf/*` (CHORD, ARP, SONG pages with the chain in the header) and
  `scratch/modules/{chord,arp}/view-*.png`.

## Assumptions
- **Tempo**: both a strip (SONG page, TEMPO 40-240 Linear, rounded to whole BPM) and tap tempo on
  Tab (mean of the last <= 4 intervals, 2 s pause restarts). Starts at 120.
- **Key / scale live on a SONG host page** (TEMPO, KEY, SCALE; the 4th strip is empty), reached
  with shift+arrows after ENV; not in the ←/→ ring (so the page ring stays instrument > ENV >
  shape > play). They are ordinary host params (`Slot::Host`), so they record/replay like any
  param. Defaults: 120 BPM, C natural minor from C3 (as before). KEY = 12 choices (relative strip,
  contract rule for > 8); SCALE = 8 (absolute zones).
- **Grid row interval** stays +3 degrees in every scale (open question 7): a fourth in 7-note
  scales, a fifth in pentatonics, a minor third in chromatic. Judge by ear.
- **Slot selection is CLI-only** (`--shape`, `--play`), fixed at start. Swapping live is M6/M7.
- **No trackpad click event exists yet** (oqo-io has none): Space is the stand-in, sending the
  *current page's* module action (Press on key-down, Release on key-up). The trackpad click
  replaces it when the touch edge delivers one.
- **Chord**: DYAD = root + fifth (a power chord; "+2" is a 3rd in a 7-note scale). ctrl = adds a 7th
  (dyad/triad become a 7th chord), opt = sus4 for that note, ctrl+opt = 7sus4. Inversion only on the
  strip. SPREAD became VOICING (CLOSE / OPEN = second-from-top drops an octave / WIDE = open + bass
  down an octave) because a continuous spread had no sensible in-between. STRUM = the time the
  whole roll takes (0-120 ms, Pow 2), not the gap, so a chord never lasts longer than 120 ms
  (the harness's key window).
- **Arp**: starts on the grid: a key pressed at or before a step's sample plays on that step (first
  step may wait up to one step); the pattern restarts at the lowest note when a new gesture starts
  from empty; the note's Off follows the gate even after keys are up. RATE default 1/16, PATTERN
  UP, GATE 60 %, OCTS 1. Four params on one page (no swing/probability/accent yet). Notes it
  generates have ids `(1 << 40) | n`. Velocity passes through from the key.
- **Order of pages**: instrument pages, ENV, shape pages, play pages, [SONG], [SETTINGS]. The
  header shows the signal path (`CHORD > ARP > SAW`); sequencer pages show their own view.
- Transport is always playing (no stop/start yet).
- Sequencers' params use the same host param machinery (smoothing per 64-frame cell) as the
  instrument's; stepped ones jump at the cell start.
- Beat pulse on the screen edge: `pulse = (1 - frac(beat))^3` from the published beat (cheap, done).

## Contract changes (for docs/modules.md)
1. **Sequencer hosting (§5, §10)**: the engine runs `keys > slot 0 > slot 1 > instrument`; an empty
   slot copies its input. Notes enter at sub-block starts (commands cut blocks); each stage's
   output is stable-sorted by `offset` and the instrument is rendered in pieces between the final
   events, so chained notes are sample-exact. `Engine::set_sequencer(slot, entry, seed)` (control
   thread, before running; swapping live stays `Command::Swap`, M6). Seeds are per track and slot.
   Sink capacity is 64 events per stage per sub-block; overflow counts into `Reply::Dropped`.
2. **Clock (§10)**: beat position is `anchor_beat + (sample - anchor_pos) / frames_per_beat`,
   re-anchored when the tempo changes (exact, independent of block splits). `Transport` is
   unchanged; added `Transport::frame_of_beat(beat, sr)` and the rule "fire grid steps at
   `ceil(x - 1e-6)`". `playing` is always true.
3. **Host params (amendment 14)**: `Slot::Host` grows TEMPO, KEY, SCALE (indices 8-10; `HOST_PARAMS`
   has 11) = the SONG page. The engine derives tempo and the global `Scale` from them;
   `Command::SetScale/SetTempo` still work (tests, harness) but the session uses params. `Unit::Bpm`
   added. `Command::SetTempo` has no `at` (applies at the next sub-block); the param route is timed.
4. **Actions (amendment 10)**: `Command::Action { slot: Sequencer(i), phase }` reaches that slot's
   `actions` at the start of the sub-block it lands in (offset 0). Instrument/Host-slot actions are
   ignored (the harness uses them as no-op splits).
5. **Telemetry / snapshot**: `Shared.seq[i]` and `seq_params[i]` (12 words) per slot, in
   `Snapshot.seq`; the view of a sequencer page gets its own params and telemetry as `ViewCtx`.
6. **Page and key map (open question 3, amended)**: ring = instrument pages, ENV, shape pages,
   play pages; shift+←/→ = ENV then SONG; SETTINGS = shift layer of ENV (as before). Space = click
   stand-in, Tab = tap tempo.
7. **Ids**: generated notes use `(1 << 40) | n`; derived notes `id.child(i)` (i < 16). A sequencer
   emits exactly one Off per On (including cancelling pending strum notes); the harness enforces it.
8. **Sequencer harness (§9 "each checkable")**: balanced, grid, params, chunks, determinism,
   realtime, cpu, view, as in writing-modules.md §7. Chunk independence for sequencers = same notes
   at the same samples for any callback size and any sub-block cut; consequence for authors: merge
   input events and steps in time order.
9. Not built (needs M6): force-releasing a slot's sounding notes on swap; sequencer hot swap.
10. `NoteMsg` stream into the engine is bounded at 64 events per sub-block (a block of commands
    that land together, e.g. a huge replay chord, drops the rest and counts them).

## Decisions / feedback
- Ed (play-test): chord → arp sounds great, all working.
- First-note arp lag is noticeable; fine for now, tune later (check the usual arp convention: key-sync restart vs grid quantise).
- Nit: chord should re-voice sounding notes when its params move, not only on the next key press.
- Live run skipped: the Mac screen was locked while I worked. Everything else (engine, session,
  harness, replay WAV/PNG) was verified headless. `live::start_audio` / `LiveFront` were changed
  to take a `Track`; they compile and are covered by the same engine/session code, but no one has
  opened the window with these changes: first thing to try.
