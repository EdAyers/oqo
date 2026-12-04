# Module authoring workflow (Phase 2, M2)

> **Status:** in progress. **Branch:** authoring

## Goal
Make writing an oqo module fast and safe for Ed and for agents. "Hackable"
is a core goal (roadmap): an agent should go from "write a module that does
X" to a playable, verified module in one sitting, without reading the engine.

Read: `docs/modules.md` (contract + "Amendments from M1"), `plans/engine.md`,
`crates/oqo-module`, `crates/oqo-engine`, `crates/oqo-mod-saw`, `crates/oqo`,
`.agents/skills/verify/SKILL.md`, `docs/methodology.md`.

## Scope
1. **Scaffold:** `just new-module <name>` creates `crates/oqo-mod-<name>`
   from a template (start with the `Voiced` instrument kind; leave clear room
   for the other kinds), registers it so the app can load it, and the result
   compiles, passes the harness and plays immediately (a sine is fine).
2. **Module registry + selection:** the app can run any registered module
   (`just run --module <name>`, or a temporary key to cycle modules; the real
   picker is M7). Keep the registry trivially simple (a list), no plugin
   loading (hosting is Phase 4).
3. **Harness, automatic for every registered module** (runs in `just check`,
   no per-module test code required), checks at least:
   - descriptor validity (`ModuleDesc::validate`);
   - offline render of a standard note/param script: no NaN/inf/denormals,
     peak and RMS within sane bounds (no blow-ups, not silent);
   - every param audibly matters: sweeping it changes a measurable feature
     (spectrum centroid, RMS, pitch, envelope...) beyond a threshold;
   - real-time safety: process under `assert_no_alloc`;
   - chunk independence at fixed split positions (see amendment 5);
   - voices release (no hanging notes after note-off + release);
   - CPU budget: render cost per voice reported, fail above a budget;
   - view renders headless to PNG for a few telemetry states (written to
     `scratch/modules/<name>/`, for a human/agent to look at).
   Failures say what to fix in plain words (they are read by agents).
4. **`just module <name>`:** one command that runs the harness for one module
   and prints a report (numbers + PNG paths + WAV path to listen to).
5. **Doc:** `docs/writing-modules.md`, short, task-oriented: scaffold → write
   DSP → params → view → check → play. Assume the reader knows Rust, not oqo.
   Link the contract for detail. Add a project skill
   `.agents/skills/module/SKILL.md` pointing at it, so agents find it.
6. Retrofit `oqo-mod-saw` to pass the harness (fix anything it finds and
   record what it found).

## Out of scope
Other kinds' templates beyond stubs (M4–M6), picker UI (M7), hot reload
(Phase 4). The second "proof" module is written afterwards by a fresh agent
using only your doc: write the doc for that reader.

## Done when
- [ ] `just new-module foo && just module foo && just run --module foo` works
      from a clean tree (test it, then delete foo).
- [ ] Harness runs for every registered module in `just check`.
- [ ] SAW passes; harness findings recorded.
- [ ] A deliberately broken module (NaN, allocation, dead param, hanging
      voice) fails with a clear message: prove each check bites (in tests).
- [ ] `docs/writing-modules.md` + module skill written.

## Assumptions

## Contract changes

## Decisions / feedback
