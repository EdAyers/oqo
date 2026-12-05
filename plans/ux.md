# UX pass: numbered pages, palm rejection, small fixes (before M7)

> **Status:** built, waiting on Ed's try. **Branch:** ux

## Goal
Ed's play-testing notes (TODO.md "more todos" + recent feedback), done before
the picker (M7) so the picker sits on them. Ed is away: make reversible
calls, record them, give him a Try it checklist with the alternatives.

Read: AGENTS.md, docs/methodology.md, `TODO.md` (all of "more todos"),
roadmap "Keyboard", "Screen", "Modulation", `docs/modules.md` (pages §4,
amendments M4–M6 + four-params), `crates/oqo` (session, ui, host_stage,
picker, edge), `crates/oqo-io`, `crates/lab-gesture` (palm/mapping prior
art), `docs/inspiration/op-1.md`.

## Scope
1. **Numbered pages** (Ed: "navigating to page X shouldn't require knowing
   I'm on page Y"). Each page has a fixed number key on the number row; the
   number belongs to the *slot*, not to what's loaded, so it never shifts
   (empty slot = a blank page saying what can go there; that's where M7's
   picker will open). Recommended map, in signal order (adjust if a better
   one appears, record why): 1 shape seq, 2 play seq, 3 instrument, 4 ENV,
   5 colour, 6 space, 7/8/9 modulators, 0 SONG (+ master glue somewhere
   sensible, e.g. shift+0). Shift+number = that page's shift layer
   (SETTINGS on ENV, ROUTING on a modulator). Show the numbers on the tab
   bar. Decide whether ←/→ and Up/Down stay as secondary nav (recommend: drop
   Up/Down; keep ←/→ only if harmless) and record it. Caps Lock / F13 stay
   untouched (`Key::is_reserved`).
2. **Modulation shortcut re-homed:** hold a modulator's page key (7/8/9) +
   touch any strip = aim that modulator there (same gesture as before, on
   the page's own key). Tap (press+release without touching) = go to page.
3. **Palm rejection.** Ed: "very easy to catch the trackpad with my palm and
   change params 1 and 4 when pressing keys". First analyse Ed's real logs
   in `/Users/edward/oqo/scratch/oqo-*.jsonl` (main checkout; copy into your
   scratch): find touches that look like palms (start position, contact
   size, duration, timing relative to key presses, edge proximity) vs
   intentional strip drags; explain the numbers. Then implement candidate
   filters behind a flag (`--palm <mode>`), e.g. edge-start margins, contact
   size, ignore touches beginning within N ms of a key press / while keys
   held, minimum travel before a touch takes effect (and then no jump: the
   strip picks up from the touch-down point). Pick a default backed by the
   data, test it against the logs (palms rejected, real drags kept), and put
   the alternatives in Try it.
4. **Remove the beat pulse** on the screen border (Ed: maybe later, with
   experimentation; leave a TODO note in the plan).
5. **Pressure → touch-cursor radius** (visual only; Ed: "looked cool").
6. **Detent feedback:** a stepped/detent value shows its label on the strip
   (LFO RATE shows "1/4", delay TIME "1/8") and haptic click on catching a
   detent (behind the existing `--haptics`? or default on; record). Needs a
   small `ParamDesc` hint (contract change; propose wording).
7. **Footer** hint line fits the window (currently truncated); it should
   reflect the new keys.

A parallel worker (branch `lfo-tweaks`) edits `crates/oqo-mod-lfo` only
(more detents, phase glide). Don't touch that crate; for item 6, read the
detent list through whatever hint you add, so new detents just work.

## Done when
- [x] Numbered pages + re-homed shortcut + footer, tests via replayed key logs.
- [x] Palm analysis written up with numbers; filter default justified;
      tested against Ed's logs.
- [x] Beat pulse gone; pressure cursor; detent labels + click.
- [x] Fixtures regenerated, `just check` green, PNGs looked at.
- [ ] Try it checklist for Ed with alternatives.

## Try it (for Ed)

Everything below is feel, which only you can judge. Quiet start: `--vol 0.1`.

```
just run --shape chord --play arp --colour drive --space delay --glue glue --haptics
```

(`--haptics` is the existing flag; detent clicks ride on it, like the stepped-param ticks.)

1. **Numbers.** Press 1, 2, 3, 4, 5, 6, 7, 8, 9, 0 and shift+0 from anywhere: each goes to the
   same page every time (tab bar shows the numbers; the lit tab is where you are). 1 CHORD,
   2 ARP, 3 SOUND, 4 ENV, 5 DRIVE, 6 ECHO, 7/8/9 modulators, 0 SONG, shift+0 GLUE. Hold shift
   with 4 (SETTINGS) or 7 (ROUTING). Try an empty slot (`just run`, then 1, 5, 9): a blank page
   telling you what fits. Do you still reach for the arrows? (They still step; see below.)
2. **Modulate.** Hold 7, touch any strip: LFO 1 aims there and the screen lands on ROUTING.
   Release without touching: you go to the LFO's page. Does the page turn waiting for key-up
   feel late? (Alternative: turn at once, aim by touching *then* the key; say if you want it.)
3. **Palm.** Rest the heel of your left hand on the pad's lower left while playing keys:
   strip 1 should stay put and a dim ring shows the ignored contact. Same for the right edge.
   Real drags on strips 1 and 4 must still work, including right at the edge. If wrong, try
   `--palm size` (size only), `--palm edge` (anything at the edge), `--palm travel` (a touch does
   nothing until it moves: taps no longer set a value), `--palm keys` (ignore touches just
   after a note), `--palm off` (the old behaviour). Numbers: `docs/palm-rejection.md`.
4. **Pressure cursor.** Press harder on the pad: the touch ring grows (visual only).
5. **No border pulse.** The beat no longer pulses the screen edge.
6. **Detents.** On 6 (delay) slide TIME: the strip says "1/8", "1/4." etc. as you catch
   a division, ticks mark them, and with `--haptics` it clicks. (LFO RATE shows no label until
   the one-line merge noted under Contract changes.)
7. **Footer** fits and lists the new keys; while holding 7/8/9 it says what the touch will do.

## Assumptions

- **Page map** is the recommended one, unchanged: 1 shape, 2 play, 3 instrument, 4 ENV, 5 colour,
  6 space, 7/8/9 modulators, 0 SONG. Glue = **shift+0** (SONG has no shift layer, so shift is free
  there). Alternatives: glue on `-`/`=` (taken by swap) or on a key right of 0. ENV on 4 and the
  modulators on 7-9 keep "signal order" with a gap for sound design later.
- **A module with no host envelope** (EnvPolicy::Own) has SETTINGS as an ordinary page, so key 4
  goes there; with neither, 4 does nothing.
- **←/→ kept** as secondary ring stepping (harmless: they step the same ring as before);
  **Up/Down and shift+←/→ removed** (their jobs are 5/6/shift+0 and 4/0). Alternative: remove
  ←/→ too if you want a single way.
- **Empty slots are blank pages** (shape, play, colour, space, glue, modulators), outside the
  ring, where M7's picker will open. `=`/`-` and Space do nothing on a blank sequencer or
  modulator page (the picker's job); effects keep their `=`/`-` fill.
- **A tap on 7/8/9 joins a filled-but-dormant modulator** (its pages appear). Going there aims
  nothing; the LFO stays silent until aimed.
- **The modulator shortcut turns the page on key release**, only if no touch used the key (the
  touch needs the page you were on). Alternative above.
- **Palm default = `auto`**: contact length >= 11 mm at touch-down (or >= 16 mm later) is a palm,
  or >= 9.5 mm within 0.03 of an edge. Backed by the logs (docs/palm-rejection.md): palms are
  12-18 mm and fingers 7-9 mm; a third of all contacts are a palm at the left edge. It rejected
  all 244 palm-like contacts and 0 of 334 real drags; palm-caused writes to strips 1/4 drop from
  46,933 to 26,038. Rejected contacts latch until they lift and show as dim rings. No ground
  truth exists, so the thresholds (`PALM_MM`, `EDGE` in `palm.rs`) are Ed's to tune by feel.
- **Taps and "no jump"**: in `travel` mode an absolute strip takes the finger's position when it
  starts to count (the finger has moved >= 0.04), not the touch-down point. Not the default.
- **Haptic click for detents is behind `--haptics`** like the stepped-param tick (default off, as
  it was). Alternative: default on.
- **Pressure ring**: radius 3.5 + 8.5*sqrt(p/150) dots (150 = p90 of Ed's logs).
- **Detent label replaces the number** while on a detent; the strip draws one tick per detent
  (the caught one long). 15 delay ticks are busy but readable; drop them if not.
- **Beat pulse removed at the source** (`Scene.pulse` stays 0; gfx untouched).

## Contract changes

- `oqo_module::ParamDesc` gains `detents: Option<&'static Detents>` (additive; the const
  constructors set `None`; `with_detents`). New `Detents` and `DetentDomain` (`Beats`, `RateHz`),
  `Detents::find/plain`; `ModuleDesc::validate` checks them. Proposed wording is in
  `docs/modules.md` ("Amendments from the UX pass"): the table is a display/haptic hint, the
  module's DSP still does the locking and must use the same table.
- **For the lead after both branches merge**: in `crates/oqo-mod-lfo/src/desc.rs` add
  `static DETENTS: Detents = Detents { labels: &DIVS, beats: &DIV_BEATS, capture: CAPTURE,
  domain: DetentDomain::RateHz };` and `.with_detents(&DETENTS)` on RATE (I did not touch that
  crate). `snap()` there and `Detents::find` use the same window (ratio within CAPTURE), so
  extra detents `lfo-tweaks` adds are labelled automatically.
- Key map (session): see "Amendments from the UX pass" in `docs/modules.md`; `docs/writing-modules.md`
  updated. The roadmap's "Keyboard" section needs the lead's edit (page keys = number row).
- Not a contract change but visible: the session now has blank pages for empty seq/modulator
  slots, so `pages` lists grew (tests updated); `Track` has a `palm` field and `oqo` has
  `--palm`, `oqo palm <logs>` and `just palm`.

## Notes for later

- **TODO (Ed's note): a tempo cue.** The border beat pulse is gone; Ed agrees some visual
  tempo cue is nice and wants it added later with experimentation (ideas: a quiet tick on the
  header, the play-sequencer's step lights).
- The picker (M7) can now open from a blank slot page (`Slot` + `is_blank`).
- Hold 7/8/9 + touch needs a page with params under the finger; on a blank page it does nothing
  and the release then goes to that modulator's page.

## Decisions / feedback
