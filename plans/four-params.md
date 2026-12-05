# One page of four params per module (Ed's call after M5)

> **Status:** done, waiting for Ed's ears (Try it) and the lead's merge. **Branch:** four-params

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
- [x] Every registered module has one page of ≤4 params; validate enforces it.
- [x] LFO single RATE with the detent design; tests: detent snaps, synced
      value follows tempo, free in between; wobble still measures right.
- [x] `just check` green; PNGs of the saw, lfo and chord pages looked at.
- [x] Try it checklist for Ed.

## Try it (for Ed)

`just run --module saw` (then `just run --shape chord`, `just run --mod1 lfo`).

SAW: one SOUND page, then ENV.
- [ ] CUTOFF, RES, SWEEP, DETUNE: does the sound still feel like a full instrument with four
      strips? Do you miss DRIVE (now fixed, mild) or VIBRATO (gone)?
- [ ] Alternative if you do: swap DETUNE for DRIVE (one line in `desc.rs`: the DSP knows
      both ends), or make RES drive the saturation too.

LFO (`just run --mod1 lfo`, hold 1 + touch a strip to aim it, then to its WAVE page):
- [ ] RATE strip: sweep it slowly. Near 1/4, 1/8, 1/8T, 1/16, 1/16T, 1/2, 1BAR the readout
      under the picture says `1/8 = 4.00Hz` and the wobble locks to the beat (the strip's own
      label still says Hz: see Assumptions). Is the capture width (+-12%, about 4% of the strip)
      right: too sticky, too fussy?
- [ ] Set it on a division, then change tempo on SONG (shift+arrows): the LFO should follow.
      Set it between detents: it should not.
- [ ] No haptic click on the detents yet (needs the app's strip code, which the parallel
      `effects` worker owns). Say if you want it as the next step.
- [ ] Alternative designs, if the detents don't feel right: (a) OP-1 split: left half of the
      strip synced divisions, right half free Hz; (b) wider/narrower windows (`CAPTURE` in
      `crates/oqo-mod-lfo/src/desc.rs`); (c) detents only at 1/4, 1/8, 1/16 plus bar.

CHORD (`just run --shape chord`):
- [ ] TYPE strip: DYAD, TRIAD, SUS2, SUS4, 7TH, 9TH. Opt (sus4) and ctrl (7th) still work on
      top. Missing the persistent SUS-with-7th combos? (hold ctrl on SUS4 for sus7).
- [ ] INV, VOICING, STRUM as before.
- [ ] Alternative: drop STRUM instead (strum is a feel thing; could live in the SETTINGS layer).

## Assumptions

- **SAW keeps CUTOFF, RES, SWEEP, DETUNE.** Cutoff is the biggest space, RES the character,
  SWEEP (host-envelope amount in octaves) is what turns a drone into a pluck/bass, DETUNE is the
  only thickness control (0..45 cents, from unison to chorus). DRIVE is fixed at its old default
  (1.54, a mild post-filter saturation; output is within a hair of before) and VIBRATO is gone:
  it was off by default, a 5.5 Hz pitch wobble is what an LFO aimed at pitch is for, and the
  saw measures as before (`just module saw`). Alternatives in Try it.
- **CHORD keeps four strips: TYPE, INV, VOICING, STRUM.** SUS is folded into SIZE as one
  stepped list (`TYPE`: DYAD TRIAD SUS2 SUS4 7TH 9TH), because a sus is "which third", the same
  musical axis as the chord's size; opt/ctrl keep working as momentary sus4/7th. Param ids
  changed: `size` + `sus` are now `type` (saved projects don't exist yet).
- **LFO is RATE, SHAPE, SKEW, PHASE** (all four of what was left once SYNC merged; the PHASE
  page is gone). RATE is a log-Hz strip, 0.05..20 Hz, default 2 Hz. Seven magnetic detents (1BAR,
  1/2, 1/4, 1/8, 1/8T, 1/16, 1/16T) with +-12% capture; at 120 BPM that is 0.5, 1, 2, 4, 6, 8,
  12 Hz, and neighbours are >= 1.33x apart so windows never touch. At 120 BPM the default 2 Hz
  is therefore the 1/4: the default LFO is tempo-locked at the default tempo.
- **A snapped value follows tempo by holding a lock in the module**, not by storing a division
  in the param: the param stays plain Hz (so mapping, recording and modulation need no
  special case). The lock persists while RATE moves < 0.4%; any real move re-decides it against
  the current tempo. Consequence: a free rate that tempo changes bring onto a division gets
  captured (3 Hz is the 1/8T at 60 BPM). Consequence 2: the strip itself doesn't move when the
  tempo changes; the readout does.
- **Detent haptics and the strip label are not done.** The strip's text ("2Hz") comes from the
  descriptor, and haptic clicks from the app's strip code; both are in the app which
  the `effects` worker owns. The view (stage) shows `1/8 = 4.00Hz`. Suggested follow-up
  (contract): a `ParamDesc` hint for detents plus a label override, so the host can click and
  print `1/8`.
- **Tombola** (not built) had 8 params in the fit test; the fit test now declares it with 4
  (SPIN GRAVITY BOUNCE BALLS). QUANT (needed for the grid check) and GATE are the likely
  ones to bring back by folding; decide when it is built. Fit-test sketches of Plaits (4: HARM
  TIMBRE MORPH MODEL), KIT, ARP, DELAY were trimmed the same way, arbitrarily; revisit then.
- **App edits kept to what the page change forces:** `crates/oqo/src/demo.rs` (the scripted
  sessions: no OSC page, RATE gesture), the regenerated fixtures, test expectations in
  `crates/oqo/tests/*` and two `session.rs` unit tests (page titles/ring). No app logic
  changed.

## Contract changes

Proposed wording for `docs/modules.md` (lead folds in):

- §Summary "Pages": replace "4 params per page, ≤3 engine pages per module (≤12 params)" by
  "**one engine page of at most 4 params** (the OP-1 rule: four knobs, no hidden screens)".
  Host pages follow unchanged.
- §4: "A module has ≤ 3 engine pages: more than 12 params is 'two modules'" becomes "A module
  has exactly one engine page of ≤ 4 params; more is a different module or a harder choice
  of what the four are. Extra settings belong to the host's layers (ENV, SETTINGS) or to the
  keys' modifiers."
- §3.3 / Challenge 5 ("Delay time can't be free or synced"): add the exception that is not
  an exception: a param may be *free and synced in one strip* if its mapping never changes:
  a plain-unit param with **tempo detents** (the module snaps near a division's value at the
  current tempo, and a snapped value follows tempo). The LFO's RATE is the example.
- Fit-test list: drop the sync/phase/colour/dirt pages (the fit test already does).
- `oqo_module::MAX_ENGINE_PAGES` is 1; `validate` says: "N params, but a module has one page
  of four params, like an OP-1 synth (four knobs, no hidden screens)...".
- LFO telemetry words: `DIV` (3, locked division + 1, or 0) and `HZ` (4, rate in effect) added;
  `HIST` moved from 3 to 5. SYNC param removed; indices are RATE 0, SHAPE 1, SKEW 2, PHASE 3.
- SAW params: CUTOFF 0, RES 1, ENV("SWEEP") 2, DETUNE 3. CHORD: TYPE 0, INV 1, VOICING 2, STRUM 3.

## Evidence

- `just check`: all green (203 tests), including the harness for every module, `fit.rs` (every
  fit-test module on one page; validate refuses 5 params and 2 pages in plain words), the LFO
  unit tests (snap inside/outside the window, snapped follows 120>150>90>60>120 BPM, free
  stays free, locked phase is a function of the beat) and the end-to-end wobble tests
  (`crates/oqo/tests/modulation.rs`: 4 Hz brightness wobble at 120 BPM and 5 Hz at 150 BPM
  from RATE alone, free 3 Hz, callback-size independence, shortcut-built wobble bass).
- PNGs read: `scratch/modules/saw/view-chord-params-high.png` (SOUND page, 4 strips),
  `chord/view-playing.png` (TYPE INV VOICING STRUM), `lfo/view-mod-page-a.png` (`1/4 = 2.00Hz`).

## Decisions / feedback
- Ed: **always four params** (shift may give four more "if desperate"). Matches OP-1, forces authors to be careful and creative (DR WAVE cyclic waveform+bitrate example, now in writing-modules.md).
- Ed likes the LFO bar-fraction snapping. Wants thirds and 3/4 added if not too cluttered. On snapping, phase audibly/visibly jumps: try a quick interpolation into the snap (low priority, experiment).
