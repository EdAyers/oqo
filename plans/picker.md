# Module picker (Phase 2, M7)

> **Status:** in progress. **Branch:** picker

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
- [ ] Picker for every slot kind in `just run`; replayed key/touch log tests
      (open, hover, select, cancel restores exactly, empty).
- [ ] Audition click-free (click detector), no audio-thread frees.
- [ ] PNGs of the picker for an instrument, an effect and a modulator slot,
      looked at.
- [ ] Docs + contract changes proposed; Try it for Ed.

## Try it (for Ed)

## Assumptions

## Contract changes

## Decisions / feedback
