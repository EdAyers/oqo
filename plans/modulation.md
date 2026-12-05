# Modulation (Phase 2, M5)

> **Status:** done, Ed played it.

## Goal
Modulators (a module kind producing a control signal) with host-owned
routing, so Ed can make a wobble bass (LFO → cutoff, then motion-record the
LFO rate later) and aim modulation at anything on the track.

Read: `plans/roadmap.md` "Modulation: motion recording" (the design agreed
with Ed, **authoritative where docs/modules.md differs**), `docs/modules.md`
(§2 kinds, §3 param pipeline, modulation table, §4 pages, all amendments),
`docs/writing-modules.md`, `crates/oqo-engine`, `crates/oqo` (session, ui,
host_stage), `crates/oqo-harness`, `docs/inspiration/op-1.md` (LFO notes).

## Design (agreed with Ed)
- Up to 3 modulator slots per track. A modulator module owns all 4 of its
  strips (e.g. LFO: RATE (free + synced divisions), SHAPE, PHASE/SKEW, ...).
- **ROUTING** = host page on the shift layer of each modulator page (like
  SETTINGS on ENV): TARGET, DEPTH (bipolar), maybe polarity / retrigger.
  TARGET and DEPTH are host params (recordable, randomisable).
- Targets: any modulatable param on the track (instrument, ENV, sequencer
  slots, later fx). Modulators can't target modulators (no cycles) unless you
  find a cheap safe rule (e.g. only lower-numbered): record the call.
- Shortcut: hold 1/2/3 + touch any strip → modulator 1/2/3 targets that
  param; land on its ROUTING page to set depth. Empty slot: shortcut fills
  it with the default LFO.
- Picker: touching TARGET opens a 2D map of the track on the stage
  (columns = modules in signal order, rows = params). Trackpad is absolute
  over the map while open, lift selects, the highlighted target previews
  live, a key picks a random target. Build also a simple page-ordered
  one-strip list as the comparison variant (flag or setting), so Ed can pick.
- Screen: a modulated strip shows its live value moving around the base
  (base stays where the finger put it).

## Scope
- Engine: modulator slots, evaluation once per 64-frame cell (split-
  independent like amendment 5), base + Σ depth × m, clamp/wrap per param
  type (contract table), no allocation; telemetry for live values.
- Modules: `oqo-mod-lfo` (synced to the clock, shapes incl. S&H/random with
  per-track seed), view. Optionally `oqo-mod-random` if cheap.
- Authoring: `just new-module x --kind modulator` template, harness checks
  for modulators (range, NaN, determinism, chunks, realtime, cpu, view),
  each biting on a broken module; doc section.
- Replay fixture: wobble bass built via the shortcut; test asserts cutoff
  wobbles at the LFO rate (measure it from the rendered audio, explain the
  number).

## Out of scope
Effects (M6), picker for modules (M7), per-voice modulation (don't rule it
out), motion recording itself (Phase 3).

## Done when
- [x] Wobble bass in `just run` via shortcut and via picker; replay → WAV + PNG looked at (incl. the 2D picker and a moving modulated strip). (Replay + PNGs done headless; the live feel is Ed's.)
- [x] Harness covers modulators; template + doc.
- [x] Contract changes proposed (lead folds in): see below.
- [ ] Try it for Ed with his three tasks: make a wobble bass; find a modulation you didn't plan; re-aim LFO 2 mid-performance. Plus 2D map vs list.

## What was built
- **Engine** (`oqo-engine`): three modulator slots (`Engine::set_modulator`), evaluated once per
  64-frame cell at the cell start (`run_mods`, split independent), highest slot first. TARGET and
  DEPTH are host params (`mod1..3.target/.depth`); `Command::SetMod` is sugar over them. The
  target table (`targets.rs`) is shared by engine, session and screen. Telemetry: effective
  params, value and telemetry per slot in `Snapshot.mods`.
- **LFO** (`oqo-mod-lfo`): RATE (0.05-20 Hz exp), SYNC (FREE, 1BAR, 1/2, 1/4, 1/8, 1/8T, 1/16, 1/16T),
  SHAPE (SIN TRI SAW SQR S&H SMOOTH; the last two seeded per track and slot), SKEW (bends the
  cycle: pulse width, ramp direction), PHASE (cyclic, own page); click = RETRIG. View: the last
  ~3 cycles scrolling past a "now" marker, a pure function of params + telemetry + tempo.
- **Surface** (`oqo/session.rs`): modulator pages after the play sequencer's, ROUTING on shift;
  hold 1/2/3 + touch a strip = aim that modulator there (the finger only points); touching the
  TARGET strip opens the picker: 2D map (default) or one-strip list (`--picker list`, grave
  key toggles live), lift selects, the highlighted target is live, Space = random target.
- **Screen**: a modulated strip keeps its base fill where the finger put it, with a bead on a
  string moving to the live value (and `~1` next to the name, the value text is the live
  value); ROUTING stage shows the target's strip as a track, the base tick, the depth bracket and
  the live bead.
- **Authoring**: harness checks for modulators (each biting: `tests/broken_mod.rs`), template
  `oqo-mod-template-mod`, `just new-module x --kind modulator` (the recipe now forwards extra
  args; it dropped `--kind` before), `docs/writing-modules.md` section 8, `verify` skill rows.

## Try it (for Ed)
`just run` (the saw with three LFOs ready; quiet start: `just run --vol 0.1`). Your three tasks:

1. **Make a wobble bass.** Play low keys (Z row). Hold **1** and touch the CUTOFF strip (strip 1
   of FILTER): the screen lands on ~1 ROUTING. Strip 2 is DEPTH (starts at +0.25): drag it up.
   Press → to the LFO's WAVE page and set SYNC (strip 2) to 1/8 or 1/4 (or leave it FREE and
   use RATE). Judge: is "hold a number, touch what you want to wobble" findable without being
   told? Does depth +0.25 as a first value feel right? Is the wobble smooth (no stairs/zipper
   on fast rates)? Does the bead on the CUTOFF strip tell you what is happening?
2. **Find a modulation you didn't plan.** On a ROUTING page (shift on an LFO page, or just
   landed) touch the TARGET strip (strip 1) and slide around the map with the finger down:
   columns are modules in signal order, rows their params; the sound changes as you move,
   lifting keeps the target; **Space** = random target. Try aiming LFO 2 at "~1 RATE" (LFO 1's
   rate) for a wobble that speeds up and slows down.
3. **Re-aim LFO 2 mid-performance.** Hold a note or play, hold **2**, touch a different strip:
   LFO 2 jumps there. Judge: does landing on ROUTING (instead of staying put) help or get in the way?

**2D map vs list**: `just run` (map) vs `just run --picker list` (one strip, sliding the finger
steps through the params in page order, one click each); **`** (grave) swaps them while the
picker is open. Say which you would keep, or both with the toggle.

Smaller things to judge: shift on an LFO page shows ROUTING (like SETTINGS on ENV); ← / → on
ROUTING goes back to the LFO's pages; Backspace on ROUTING unplugs the modulator (TARGET → OFF);
OFF keeps the LFO's pages; the LFO view (trace + "now" bead).

## Evidence
- `just check` green (198 tests). New: `oqo/tests/modulation.rs` (the wobble measured from the
  rendered audio: brightness of a held saw wobbles at **4.00 Hz** for SYNC 1/8 at 120 BPM
  (0.25 s per cycle), 5.0 Hz at 150 BPM, 3.0 Hz free at RATE 3; no wobble at depth 0; the
  replay of `fixtures/modulation.jsonl` built with the shortcut gives 4.00 Hz in 2.7-4.2 s; the
  samples are identical for callbacks of 1/64/256/1000 frames and across runs),
  `oqo/tests/modulation_ui.rs` (shortcut, ROUTING on shift, picker map/list, random, determinism),
  `oqo-engine` targets tests, `oqo-harness/tests/broken_mod.rs` (a broken modulator per check),
  `tests/template.rs` (modulator template passes, scaffold tokens).
- PNGs looked at: `scratch/wobble-frames/` (ROUTING, LFO page, ENV with the sustained note,
  FILTER with the `~1` strip and bead), `scratch/picker-map/`, `scratch/picker-list/`,
  `scratch/modules/lfo/view-mod-*.png`. They found and fixed: overlapping DEPTH text on ROUTING,
  "T1" instead of the target name on the TARGET strip, stale dots under the picker, a clipped
  hint line.
- The harness `chunks` check found a real LFO bug: an f32 phase just below a cycle rounded to
  1.0 and wrapped to the cycle start (a one-cell glitch at an exact cell boundary).
- `just run --secs 3 --vol 0.02 --no-touch --no-log --selftest`: runs clean (no drops) with the
  dormant modulators in the real callback; the live feel of an aimed modulator is yours.

## Assumptions
- **Slots are pre-built, pages appear on first aim.** The app creates an LFO in all three slots
  (`--mod1/2/3 <id>` choose, `--no-mod` empties); a slot costs nothing until its TARGET is not OFF
  (it is not even run). Its pages join the ring on the first aim and stay (OFF unplugs, pages
  remain). This keeps `Command::Swap` (M6) out of M5 and makes "empty slot fills with the default
  LFO" free.
- Modulators may aim at **lower-numbered** modulators' params (slot 3 → 1 and 2, 2 → 1); the
  engine evaluates slot 3 first. Cheap, acyclic by construction.
- First aim sets DEPTH +0.25 if it is still 0 (an aimed modulator with no depth is silent).
- The shortcut lands on the ROUTING page (outside the ring, like SONG); ←/→ from it goes to the
  modulator's pages. The pointing finger sets nothing.
- Picker: opens when a finger lands on TARGET (strip 1 of ROUTING); covers stage + strips while
  open; the map is absolute over the whole pad; **Space** = random (no click action is sent to
  the module while it is open); **`** toggles map/list; lifting selects (the highlighted target
  is already live, so there is no cancel). Columns of modulators that have no pages yet are hidden.
- List variant: relative, 14 entries per pad height, OFF first.
- Not targets: stepped params, SONG (tempo/key/scale), other host settings. GLIDE and ENV are.
- Modulators get no notes and no sidechain yet (key-sync, follower: later); `actions` arrive with
  the next cell. Depth/target are not smoothed (the cell ramp makes a change click-free).
- Unipolar polarity is supported by the host and checked for range, but no unipolar module exists
  to exercise it. `oqo-mod-random` was optional and is not built (S&H and SMOOTH are LFO shapes).
- `SYNC` defaults to FREE (RATE does something at once); the LFO's default rate 2 Hz.
- PHASE sits on its own page (cyclic, relative strip), so WAVE keeps RATE SYNC SHAPE SKEW.

## Contract changes (for the lead to fold into docs/modules.md)
1. **§3/§4 host params 11 → 17**: `mod1..3.target` (stepped, 64 labels: choice 0 = OFF, choice `k` =
   entry `k-1` of that slot's target table) and `mod1..3.depth` (bipolar ±1, **not modulatable**).
   Host pages: `ROUTING` per modulator (`host_params::ROUTING_PAGES`) = the shift layer of that
   modulator's pages. Replaces "a MOD page with depth strips" in §4.
2. **§7 modulation as built**: `Command::SetMod` is sugar over the two host params (the engine
   looks the target up in the table); `Slot::Modulator(i)` addresses a modulator's own params and
   actions. The engine runs `run_mods` at the first block of every 64-frame cell: highest slot
   first, `process(frames = 64, notes = [], sidechain = None, actions since the last cell)`, the
   value clamped to the polarity range (NaN → 0), added as `depth × value` in normalised units to
   the target's base after smoothing (then clamp/wrap), and the param ramps from the previous
   cell's end value to the new one over the cell.
3. **§7 "not another modulator's params" relaxed**: slot j may target params of slots i < j. The
   target table (`oqo_engine::targets`) is, in order: shape/play sequencer params, instrument
   params, ENV a/d/s/r, GLIDE, then lower modulators' params; stepped params are never targets;
   at most 63 entries.
4. **Engine API**: `Engine::set_modulator(slot, entry, seed)` (control thread, before running;
   seed per track and slot); a slot with a module but TARGET OFF is not evaluated. `Swap` is still
   M6.
5. **Telemetry/snapshot**: `Shared.modu[3]`, `mod_params[3]`, `mod_values`; `Snapshot.mods: [ModSnapshot; 3]`
   (telemetry, effective params, value); the effective-param cell grew from 32 to 40 words (host
   params cell = 24 words). `Unit::Degrees` added.
6. **View**: the host owns row 0 of a modulator's stage (target, depth, `shift: ROUTING`); the
   module's `View` gets the stage minus that row. No `ViewCtx` change. §13.7's scrolling trace
   became "a pure function of params + telemetry (value, phase, last 8 random draws) + tempo".
7. **§13.7 as built**: params RATE, SYNC (8 choices), SHAPE (6), SKEW, PHASE; pages WAVE and PHASE;
   action RETRIG; telemetry value, phase, draw counter, 8 draws.
8. **Surface**: hold 1/2/3 + strip, grave toggles the picker mode, Space is the dice while the
   picker is open, Space on a modulator page clicks its action, ←/→ on ROUTING returns to the
   modulator. `Session` is still a pure function of the log (the picker's dice is a seeded xorshift).
9. **Authoring/harness (§9 "checkable")**: modulator checks `range moves params chunks determinism
   realtime cpu view`; modulators must be called with any 1..=64 frames and advance by `ctx.frames`;
   harness exposes `modulator::drive` for tests.

## Resume
Nothing in flight. If Ed picks the list picker over the map (or wants only one), the other is
~80 lines in `session.rs` (`picker_move`) and `ui.rs` (`picker_overlay`) to delete.

## Decisions / feedback
- Ed: working. **Keep the 2D map picker** (prefers it to the list).
- Nit: LFO RATE and SYNC must be one param (RATE does nothing unless SYNC is FREE; it also breaks the contract rule "no param may change another's mapping"). OP-1: negative = synced, positive = free; room to innovate.
- Nit: one page of 4 params per module: drop the LFO PHASE page and the saw OSC page (extra pages go against the spirit of 4 params).
(Ed's verdict on map vs list and the three tasks goes here.)
