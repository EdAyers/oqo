# Authoring friction from the Plaits/reverb round

> **Status:** done, awaiting merge. **Branch:** authoring2

The `dsp` worker wrote Plaits + a reverb following docs/writing-modules.md and
logged friction: read the "Friction log" in `plans/dsp.md` (9 items). Fix
them at the root (Ed: "encode lessons in structure"). Read AGENTS.md,
docs/methodology.md, docs/writing-modules.md, crates/oqo-harness,
scripts/new-module.sh, crates/oqo/tests/{module_picker,effects}.rs.

1. App tests find picker cards **by module id** (helper), so registering a
   module never breaks them. Prove: register a throwaway module locally,
   tests still pass, remove it.
2. Harness: instruments sweep **every stepped choice** too (output, realtime,
   cpu per choice; keep total time sane: cap or sample if many choices,
   explain the number). Plaits' 24 models then get covered by `just module`.
3–5, 7, 8: doc fixes (`Ramp::at` = end of frame i, or change the API/doc so
   they agree: decide; "never look ahead inside a call"; polyphonic views
   keep their own history; tests that call the engine need `enable_ftz()`
   (or make the harness/test helpers call it so nobody has to remember);
   label length limits (and validate them); what a good `about` reads like).
6. Vendored crates: move `crates/mi-plaits-dsp` to `vendor/` excluded from
   the workspace lints/fmt/doctests (root Cargo.toml edit is fine here),
   remove the local `#![allow(warnings)]` hacks if no longer needed; record
   the convention in AGENTS.md layout + writing-modules.
9. `just new-module x --kind effect` requires/asks for `--slot colour|space`
   (no silent default).

Small commits each passing `just check`; never touch main, roadmap, TODO.
Hand back: per item resolution + evidence.

## Assumptions

- Item 1: `oqo::demo::card_xy/card_x(slot, id)` computes a card's pad position from the real
  picker grid; the "which cards" test checks an ordered subset (EMPTY first), not equality.
- Item 2: cap 48 choice runs per module (`rig::MAX_CHOICE_RUNS`), 2.6 s each; per-choice
  output must be finite, no denormals, peak in 0.02..0.95, rms <= 0.5 (same as defaults).
- Item 3: kept `Ramp::at` = end of frame i (it is what makes consecutive calls join); fixed
  doc + rustdoc instead of the API.
- Item 7: `rig::new_engine` and `replay` set FTZ. Consequence: on aarch64 the instrument
  denormal check cannot fire (the host's gain stage flushes), so its bite test is cfg'd to
  non-aarch64; the check stays for platforms without FTZ.
- Item 8: stepped label limit is 10 chars hard (validated, strip has 22 cells), <= 7 advised.
- Item 9: error (not an interactive prompt) when `--slot` is missing; glue accepted too.

## Decisions / feedback
