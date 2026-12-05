# UX pass: numbered pages, palm rejection, small fixes (before M7)

> **Status:** in progress. **Branch:** ux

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
- [ ] Numbered pages + re-homed shortcut + footer, tests via replayed key logs.
- [ ] Palm analysis written up with numbers; filter default justified;
      tested against Ed's logs.
- [ ] Beat pulse gone; pressure cursor; detent labels + click.
- [ ] Fixtures regenerated, `just check` green, PNGs looked at.
- [ ] Try it checklist for Ed with alternatives.

## Try it (for Ed)

## Assumptions

## Contract changes

## Decisions / feedback
