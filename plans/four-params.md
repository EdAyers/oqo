# One page of four params per module (Ed's call after M5)

> **Status:** in progress. **Branch:** four-params

## Goal
Ed: "remove the PHASE and OSC screens; they go against the spirit of having 4
parameters per module (they are extra parameter screens)." So every module
has **exactly one engine page of ≤ 4 params** (OP-1: synths have four
parameters). Host pages (ENV, SETTINGS, ROUTING, SONG) are unaffected.

Also Ed: "on the LFO, rate and sync should be a single param. If sync is not
FREE, rate does nothing. OP-1 does negative = synced, positive = free. We
might be able to innovate on the design here." (It also breaks the contract
rule "no param may change another's mapping".)

Read: AGENTS.md, `docs/modules.md` (§3 params, §4 pages, amendments),
`docs/writing-modules.md`, `docs/inspiration/op-1.md` ("Thoughtfully
limited": params should span a large but interesting space),
`crates/oqo-module` (validate, MAX_ENGINE_PAGES), every `crates/oqo-mod-*`,
`crates/oqo-harness`, templates, `scripts/new-module.sh`.

## Scope
- **Contract:** `MAX_ENGINE_PAGES = 1`, max 4 params, enforced by
  `ModuleDesc::validate` (and thus the harness) with a plain-words message
  that says why (one page of four, the OP-1 rule). Update fit tests.
- **saw:** pick the best 4 of its params (FILTER + OSC) so the 4 strips span
  a large, interesting space; fold or drop the rest (e.g. one strip doing
  two related things musically is fine if it's one mapping). Record the call
  and why. Re-check it sounds good across the range (harness `params`, demo).
- **lfo:** one RATE param replacing RATE + SYNC. Recommended design (record,
  Ed may overrule): one log-rate strip with **magnetic tempo-synced detents**:
  near a musical division (1BAR…1/16T) the value snaps to it (haptic click,
  label "1/8"), and a snapped value follows tempo changes; between detents it
  is free Hz. Alternatives to mention in the Try it: OP-1 split (left synced,
  right free). Then fit SHAPE, SKEW, PHASE (or whatever is best) into 4.
- **chord:** 5 params today (SIZE, SUS, INV, VOICING + STRUM on a PLAY
  page). Fit into 4 (e.g. SUS is also on the opt key). Record the call.
- **fm, arp, templates:** already 4 / check.
- **Docs:** `docs/writing-modules.md` (the rule + how to choose 4: big
  interesting space, no dead zones), proposed contract wording under
  "Contract changes" here (lead folds into docs/modules.md).
- A parallel worker (branch `effects`, M6) is changing the engine, app
  session and adding effect modules. Stay in `oqo-module` validate, the
  `oqo-mod-*` crates, harness messages if needed, templates, docs. If the
  app needs a change (e.g. page ring assumptions), keep it minimal.

## Done when
- [ ] Every registered module has one page of ≤4 params; validate enforces it.
- [ ] LFO single RATE with the detent design; tests: detent snaps, synced
      value follows tempo, free in between; wobble still measures right.
- [ ] `just check` green; PNGs of the saw, lfo and chord pages looked at.
- [ ] Try it checklist for Ed.

## Try it (for Ed)

## Assumptions

## Contract changes

## Decisions / feedback
