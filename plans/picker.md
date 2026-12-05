# Module picker (Phase 2, M7)

> **Status:** built, waiting on Ed's try. **Branch:** picker

## Goal
Choose the module in any slot with keys + trackpad, no pointer UI, and make
it obvious *which slot* you're changing (Ed on M6: "I can get the modules to
change but I don't understand what's controlling which module changes").
Finishes Phase 2. Ed is away: reversible calls are yours, record them, Try it
with alternatives.

Read: AGENTS.md, docs/methodology.md, roadmap (Keyboard: numbered pages;
Modulation: the 2D target map Ed liked), `docs/modules.md` (§2 kinds, slots,
`Command::Swap`/`Clear`, amendments M4–M6, four-params, UX pass),
`plans/ux.md`, `plans/effects.md`, `plans/modulation.md`, `crates/oqo`
(session, ui, picker.rs = the target map, host_stage empty-slot page),
`crates/oqo-modules` (registry), `docs/inspiration/op-1.md`.

## Design (recommended; adjust with reason)
- **Open:** press the current page's number key again (5 then 5 = pick the
  colour module). On an empty slot's page, touching the pad opens it too.
  The picker header names the slot in words ("5 COLOUR: pick an effect").
- **Same idiom as the target map** (Ed's favourite): compatible modules for
  that slot (registry filtered by kind / effect slot) laid out on the stage,
  trackpad absolute over them, lift selects, Esc / the number key again
  cancels. Include an EMPTY entry (bypass / clear).
- **Audition:** hovering previews the module live (click-free crossfaded
  swap as you move, params at defaults or carried by id); cancel restores
  the original instance and params exactly. Measure that rapid hovering
  doesn't click, allocate on the audio thread, or pile up retired modules.
  If live audition is too risky for sequencers/modulators, preview only
  instruments/effects and record why.
- Each entry shows the module's name and a one-line description (add a
  short `about` to `ModuleDesc` if missing: contract change, propose
  wording) and maybe its 4 param names.
- **`=`/`-`:** keep as a quick cycle or remove; decide (recommend: remove,
  one way to do it), update footer/docs.
- Modulator ROUTING targets follow by id across swaps (exists since M6).

## Done when
- [x] Picker for every slot kind in `just run`; replayed key/touch log tests
      (open, hover, select, cancel restores exactly, empty): `crates/oqo/tests/module_picker.rs`.
- [x] Audition click-free (click detector, with a control that bites), no audio-thread
      frees (`assert_no_alloc` over push + process, exact count of modules returned).
- [x] PNGs of the picker for an instrument, an effect, a sequencer and a modulator slot,
      looked at (`scratch/module-picker/<inst|fx|seq|mod|space-empty>/`).
- [x] Docs + contract changes proposed (`docs/modules.md` "Amendments from M7", `verify` skill,
      `writing-modules.md`); Try it for Ed.
- [ ] Ed's try.

## Evidence
- `just check` green (279 tests). New: 12 in `module_picker.rs`, 1 in `oqo-engine/tests/swaps.rs`
  (modulator Clear), 1 in `oqo-modules` (every `about` filled), 1 in `picker.rs` (grid hit).
- Click detector (rapid hopping ~10 s, every slot kind, max sample step inside a swap's 20 ms
  fade vs the same sound elsewhere): colour 0.427 vs 0.406, instrument 0.390 vs 0.446, space
  0.017 vs 0.013, play sequencer 0.032 vs 0.027 (limit 1.5x). The control, swapping the
  instrument every 5 ms through the same engine, steps 0.305 vs 0.051 (6x): the detector bites,
  and the 25 ms gap is what keeps the picker clean.
- No allocation or free with the guard on over the whole hopping log; every module that left
  came back through `Reply::Retired` (count equals loads into occupied slots); nothing dropped.
- Live: `just run --selftest --secs 7 --vol 0.02 --no-touch --no-log --space delay` (synthetic
  keys + a synthetic finger resting on picker cards: drive in/out, delay out): 2 modules
  swapped out and freed off the audio thread, no engine drops.

## Try it (for Ed)

Quiet start, everything filled so every slot has something to replace:

```
just run --shape chord --play arp --colour drive --space delay --glue glue --vol 0.1
```

Hold a few notes (arp/chord make them easy), and:

1. **Open.** Press **5** (colour), then **5** again: the stage becomes cards (EMPTY, DRIVE),
   header "5 COLOUR: pick an effect", "now DRIVE". Is it obvious *which slot* you are changing?
   Try 1, 2, 3, 6, 7, 8, 9 and shift+0 the same way (press the key twice).
2. **Audition.** Rest a finger on a card: after a beat the module swaps in, "[hearing]" moves
   to it. Slide EMPTY < > DRIVE (or SAW < > FM on 3; ARP/CHORD/EMPTY on 1/2). Does it sound clean?
   Does the beat before it loads feel too slow (60 ms) or too eager?
3. **Lift** keeps what you heard. **Esc**, or the slot's number key again, puts the original back:
   change a knob first (CUTOFF), swap to FM and cancel: is the knob where you left it? (An LFO
   aimed at CUTOFF stays aimed.)
4. **Empty slots.** Go to 6 with no space effect (`just run`): blank page; touch the pad: the
   picker opens under your finger. Same on a blank sequencer / modulator page.
5. **EMPTY** on a filled slot clears it (modulator too: it becomes "MOD 2" again).
6. `=` and `-` are gone. Do you miss them?

Alternatives, if something feels wrong (all in `crates/oqo/src/session.rs`, constants):
- `DWELL_MS` (60): shorter = more eager; 0 = audition on every card crossing (then the 25 ms
  `SWAP_GAP_MS` still limits the rate).
- Open by touching a blank page could be annoying with a stray finger: drop it (the key is
  enough) in `Session::touch`, the `blank` branch.
- Picker without live audition (hear only on lift): set `DWELL_MS` to a huge number.
- A list instead of cards (like the target picker's list mode): not built; cards were the
  brief's choice, and with 2 to 3 cards a list would not be better.

## Assumptions
- **Open = the slot's key while you are already on its page.** So 3 on the SOUND page opens at the
  first press (you are already there); from anywhere else the first press goes to the page, the
  second opens. A multi-page slot (none exist since four-params) would step through its pages
  and open after the last. 4, 0 (SONG) have nothing to pick and just stay.
- **Touching a blank page opens the picker** (brief). Risk: a stray finger on a blank page; palm
  rejection runs first.
- **Audition for every kind**, sequencers and modulators included: engine tests already cover
  sequencer swaps (held notes replayed, Offs sent) and modulator swaps (value lerps 20 ms); the
  click detector run includes the play sequencer. A modulator that is not aimed makes no
  sound, so for those you only see the card change.
- **Dwell 60 ms, gap 25 ms.** The engine cuts a running crossfade short when the next swap of
  the slot arrives (instrument bank, effect, "a second swap within 20 ms" in modules.md), a click.
  The fix is on the session side: never swap a slot twice within 25 ms, and a flick that lifts
  inside the gap keeps what was heard. Not engine work, because with the dwell it cannot happen
  by hovering; by hand (a cancel key press within 25 ms of a load) it still can.
- **Cancel restores a fresh instance with exact params**, not the original instance (it was
  returned to the control thread and freed; keeping it would mean a parked module and a
  fourth fade state in the engine). Delay buffers, LFO phase restart as in any swap.
- **Params are carried from the module that was there when the picker opened** (by id, else
  defaults), never from the previous hover. Commit to FM then SAW again later loses what FM
  never had (CUTOFF back at default): same as the old `=`.
- **Modulator TARGETs** are re-derived from the originals after each load; a modulator aimed at
  CUTOFF is OFF while FM is loaded and aimed again on cancel or on hopping back.
- **`=` / `-` removed** (one way to do it; `Key::Equal`/`Minus` are unbound again).
- **EMPTY first**, not for the instrument (one must play). For modulators EMPTY needed
  `Command::Clear` for modulator slots (new, tested).
- **While the picker is open other fingers are inert** and Esc cancels instead of releasing the
  trackpad (a second Esc releases). Notes play (that is how you audition).
- **Cards** are at most 4 across (23 cells), two rows beyond four; 2-3 cards fill the pad's width.
  Each shows name, `about`, the four param names (no presets: M7 was not asked to).
- `about` texts are mine; reword freely (`desc.rs`, <= 60 chars).
- Tab bar: with a blank page's longer title the `S+0 GLUE` tab clips at the window edge in
  the 1280x720 PNGs (pre-existing from the UX pass, not touched).

## Contract changes
- `ModuleDesc::about: &'static str` (+ `MAX_ABOUT`, validated; registry test refuses empty/TODO).
  Every `ModuleDesc` literal in the repo got the field (tests: `""`).
- `Command::Clear` accepts `Slot::Modulator(i)` (engine returns the module, TARGET to OFF).
- Session: `slot_picker: Option<SlotPicker>`, `slot_entries`, `slot_key`, `slot_words`,
  `DWELL_MS`, `SWAP_GAP_MS`; `swap_slot` unchanged for callers (now `swap_from` underneath);
  `cycle` and `=`/`-` removed; `host_stage::empty_effect/empty_slot` take the key's name.
- `oqo::demo::Builder::path` (hover path for tests), `picker::{grid, grid_hit}`.
- Wording for `docs/modules.md` is already in "Amendments from M7" on this branch.

## Decisions / feedback
