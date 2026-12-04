# Module authoring workflow (Phase 2, M2)

> **Status:** built, waiting on the lead's review (and the fresh-agent proof module). **Branch:** authoring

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
- [x] `just new-module foo && just module foo && just run --module foo` works
      from a clean tree (test it, then delete foo).
- [x] Harness runs for every registered module in `just check`.
- [x] SAW passes; harness findings recorded.
- [x] A deliberately broken module (NaN, allocation, dead param, hanging
      voice) fails with a clear message: prove each check bites (in tests).
- [x] `docs/writing-modules.md` + module skill written.

## What was built
| piece | where |
|---|---|
| Registry: a plain `REGISTRY: &[&ModuleEntry]` + `find(id)` / `ids()`; `just new-module` appends at the `new-module:` marker comments | `crates/oqo-modules` |
| App selection: `--module <id>` for `just run` and `just replay`; `oqo modules` lists them (default stays `saw`) | `crates/oqo/src/main.rs` |
| Harness library + `oqo-harness` bin (`just module <id>`, `--all`) | `crates/oqo-harness` (`checks.rs`, `rig.rs`, `dsp.rs`, `view.rs`, `alloc.rs`) |
| `just check` runs the harness for every registered module (+ the template) | `tests/registry.rs`, `tests/template.rs` |
| Each check biting on a deliberately broken module (15 faults) | `tests/broken.rs` |
| Template = a real, compiling, harness-tested module (sine + TIMBRE/FINE); `scripts/new-module.sh` copies + renames + registers it | `crates/oqo-mod-template`, `scripts/new-module.sh` |
| Doc + skill | `docs/writing-modules.md`, `.agents/skills/module/SKILL.md`, `verify` skill row, `AGENTS.md` layout line |
| Engine: `EnvPolicy::Own` honoured (see Contract changes) | `crates/oqo-engine/src/engine.rs` |
| `[profile.test] opt-level = 2` so the harness is ~1.5 s per module in `just check` and its CPU numbers mean something | root `Cargo.toml` |

Checks (names as in the report): `descriptor`, `output`, `params`, `realtime`, `chunks`, `release`, `cpu`, `view`; thresholds are constants at the top of `checks.rs`, and the docs table lists them. Non-`Voiced` kinds: `descriptor` runs, the rest report `skip` (M4-M6).

## Evidence
- `just check` green after each commit.
- **From a clean tree:** `just new-module foo` → `just module foo` (all 8 checks pass, PNGs + WAV written) → `oqo replay <fixture> --module foo` (10.6 s, no NaN, peak 0.25, onsets as the log) → live `oqo --module foo --secs 4 --selftest --vol 0.02 --no-touch --no-log` (windowed; opened, played, quit by itself, no abort from the allocation guard). Then foo was deleted and the registry restored.
- **Each check bites** (`cargo test -p oqo-harness --test broken -- --nocapture` prints the messages). Faults and what the harness said:
  - NaN at max TONE → `output`: "266496 NaN/inf samples with params all-max (first at 0.100 s)"
  - subnormal output → `output`: "266496 denormal samples with params defaults"
  - too loud → `output`: "peak 1.000 rms 0.249 (limits 0.95 / 0.5): driving the master clipper"
  - silent → `output`: "peak 0.0003 < 0.02: nearly silent at default params"
  - `vec![]` in process → `realtime`: "35484 allocations/frees (2270976 bytes) inside process/start/reset"
  - TONE never read → `params`: "param tone (TONE, index 0) changed nothing audible when swept across its range"
  - `EnvPolicy::Own` voice that never returns `Done` → `release`: "4 voice(s) still active 2.5 s after note-off (hanging note)"
  - LFO stepped once per `process` call → `chunks`: "output changes by 160.1% of peak (limit 3%) when the host splits sub-blocks every 61 frames"
  - 120 `sin` per sample → `cpu`: "6.57% of a core per voice at 48 kHz (4 voices: 26.3%), budget 3%"
  - `v[3]` on an empty Vec in DSP → reported as `panicked: index out of bounds...`, not a crashed test run
  - duplicate param id → `descriptor` fails, every other check reports `skip: fix the descriptor first`
  - view that panics on small canvases / draws nothing → `view` fails; view that ignores telemetry → `view` warns
  - control: a good module (and a good `Own` module that returns `Done`) passes everything.
- **PNGs looked at** (`scratch/modules/saw/view-*.png`, 1280x720): the SAW screen at idle (filter curve at 1400 Hz, strips at defaults), and chord with all params at 0.8 (curve peak moved to ~4.8 kHz Q4.7, strips at 80%, voice dots visible on the curve). (The foo scaffold's PNGs were written by the same run; the harness checks they have ink.)

### SAW retrofit: what the harness found
Nothing needed changing in SAW. Numbers: peak 0.899 / rms 0.070 on the stress script (9 notes on 8 voices), 0.2% of a core per voice, voices free 0.3 s after note-off, every param moves at least two features (`DETUNE`, `VIBRATO`, `ENV`... see `just module saw`). Two things worth knowing:
1. The first chunk-independence tolerance (0.002 absolute) failed on SAW at 0.0032. Not a SAW bug: the host hands voices piecewise-linear env/param ramps (amendment 5), so splitting a sub-block moves the filter-sweep curve a little (0.5% of peak). The check now uses fixed split patterns and a 3% of peak tolerance; a module that really depends on call boundaries is off by 100%+ (broken test).
2. SAW's 9-note stress peak (0.899) is close to the 0.95 limit: fine today, but a hotter default would trip `output`.

## Try it (for Ed)
Nothing here needs your judgement of feel; two optional listens:
- `open scratch/modules/saw/demo.wav` (a phrase, a chord, then each param swept in turn; run `just module saw` first if it is missing).
- `just new-module foo && just run --module foo --vol 0.1`, play it, then undo with `git checkout crates/oqo-modules && rm -rf crates/oqo-mod-foo` (and drop its line from `crates/oqo-modules/Cargo.toml`).

## Assumptions
- The registry is a new crate `oqo-modules` (a `static` slice), not inside `oqo`: the harness and the app both need it, and a new module touches only this crate. The app's `DEFAULT_MODULE` stays `saw` (the replay fixtures are SAW-specific); `--module <id>` selects others for `run`/`replay`. No in-app cycling key (M7 has the picker).
- The harness is its own crate (`oqo-harness`) and depends on `oqo` (lib) so the PNGs are the app's real screen (`ui::build`), not a lookalike.
- The RT check uses a **counting allocator** (`oqo_harness::alloc::CountingAlloc`, same rule as `assert_no_alloc`: allocation *or free* counts) rather than `assert_no_alloc` itself, because `assert_no_alloc` aborts the process, so a broken module could not fail a test with a message. The check detects when the allocator is not installed in the binary and fails loudly. The app/engine keep `assert_no_alloc` on the real callback.
- "Params audible" = sweep (5 points; every choice for stepped; 4 for cyclic) on two notes (degree 3 and 12), other params at default, and compare level, spectral centroid (steady and attack), envelope shape, beating, autocorrelation pitch, pitch wander, stereo width against fixed thresholds. A param only audible in a context the harness doesn't play will read as dead (doc says so: widen range or tell the lead).
- Chunk independence: three fixed no-op split patterns (every 61 frames; every frame around note onsets then every 211; fibonacci positions) compared with the unsplit render, tolerance 3% of peak (see SAW finding 1). Splits are forced with `Command::Action(Release)` on the instrument slot, which the host currently ignores.
- CPU budget 3% of one core per voice at 48 kHz (best of 3, wall clock, all `default_voices` sounding); SAW is at 0.2%. Wall-clock timing can be noisy on a loaded machine, but the margin is >10x for real modules.
- The template is a real workspace crate (`oqo-mod-template`, id `template`, not registered) so it can never rot: a test runs the harness on it and checks the tokens the scaffold script replaces.
- Names: 2-16 lowercase letters/digits (id = crate suffix = `--module` value).
- Warnings (`warn`) don't fail `just check` (>8 params; view ignores telemetry). The template itself must have none.

## Contract changes
1. **`EnvPolicy::Own` is now implemented by the engine** (the contract §6 had it, M1 ignored it): no host ADSR, `ctx.env` = 1, the voice lives until it returns `VoiceStatus::Done`. The ENV page is still shown by the session (M3's job to hide it for `Own`).
2. Amendment 5 interpreted as above (fixed split patterns + relative tolerance, not bit-exact).
3. Harness-only convention, worth folding into docs/modules.md when M4 lands: when the engine starts delivering `Action`s to modules, the harness's split no-ops (Release without Press) will reach them; a module must ignore a Release it never saw a Press for.
4. `ModuleEntry` unchanged; the registry is the list of `&ModuleEntry` the contract §2 anticipated.

## Ideas not built (for the lead to triage)
- Harness for the other kinds as they arrive (M4-M6): the check list in `run()` is the place; `rig.rs` is voiced-specific.
- A `rtsan`-style check for locks/syscalls in `process` (still open in the verify skill).
- `just module` could diff PNGs between runs to flag unintended view changes.
- Per-module harness overrides (e.g. "this param needs a held 3 s note") if a real module needs them; none does yet.

## Contract changes (proposed, from the fm friction round)
Proposed wording for **docs/modules.md amendment 5** (lead to fold in; replaces "piecewise-linear ramps per sub-block"):

> 5. **Voices see split-independent values.** The host renders on a global 64-frame grid and additionally cuts at command times; none of that is visible to a module. `VoiceCtx.env` is an `EnvBlock`: the host envelope exactly per frame (`env.at(i, n)`, `from`, `to`), the same numbers the host multiplies the output by. Params are smoothed once per global 64-frame cell and each `Ramp` is a slice of that cell's straight line, so `ramp.at(i, n)` is bit-identical however the cell is cut (stepped params jump at the cell start). A param command takes effect at the next cell start (<= 63 frames, ~1.3 ms); note events stay sample-exact. A host-envelope voice is freed on the exact frame its envelope falls below 1e-4. `Ramp` has private fields: construct with `Ramp::new/flat`. `pitch` stays a plain per-block ramp (constant unless a bend event moves it). The harness `chunks` check therefore compares against the unsplit render at 1e-4 of peak (-80 dB; saw and fm: exactly 0).

Other:
- `VoiceCtx.env` type changed `Ramp` -> `EnvBlock<'a>` (`at`, `from`, `to` still work; `Ramp` fields are no longer public to struct-literal).
- Idea, not done: numeric values for stepped params (`ParamKind::Stepped { labels, values }`) so DSP and view need no private table. Today the doc says: one const table next to the labels.
- Idea, not done: sample-accurate param commands (re-plan the remainder of the cell) if a module ever needs < 1.3 ms param timing.

## Friction round 2 (fm proof): what changed
Source: `plans/authoring-proof.md`. Commits on `authoring` after the proof.

**1. Root cause (fm item 5).** Per-sub-block linear ramps made `ctx.env`/params non-linear-use depend on split positions, plus a second hidden cause found while tightening: a host-env voice was freed at the end of the sub-block in which env < 1e-4, so the tail cut moved with the splits.
- `EnvBlock` (per-frame exact env), params smoothed once per global cell and sliced (`Ramp::cell_slice`, `Ramp::at` bit-exact), exact-frame voice free. Engine test `env_and_param_values_do_not_depend_on_command_splits` (non-linear use of env and a moving param, splits every 37 frames + odd positions, `assert_eq!` bit-identical).
- **CPU (harness `cpu`, saw, 3 runs each, release build):** before 0.21% of a core per voice (8 voices 1.7%), after 0.23% (1.9%): about +10%, from `Ramp::at` doing int-to-float conversion and the per-frame env array; negligible in absolute terms (3% budget). fm: 0.11% with its private envelope, 0.13% with `ctx.env` (8 voices 1.0%).
- **chunks tolerance:** 3% -> 0.01% of peak (1e-4, -80 dB). saw: was 0.52%, now exactly 0; fm: exactly 0; the harness's good `Own` module differs 0.003% (its `Done` cut is block-granular; that is the module's own, hence not 1e-6).
- **fm workaround no longer needed:** fm now drives INDEX from `ctx.env.at(i, n)` (private `sweep` removed); passes everything. Sound note for Ed: the index now follows the host ADSR (so the ENV page shapes the pluck, release also darkens), not a fixed 0.4 s decay; SNAP still sets how much. Worth a listen.
- Side effect to know: a param command now lands up to 63 frames later than before (stepped values too).

**2. Chunk messages.** Failure names the script event nearest the first divergence (`note-on id 1 (scale degree 3) at frame 53, 26 frames earlier`), picks a hint by whether the divergence is at a note start or later, and the generic hint now lists the real remaining causes (`.to`/`.from` read once per call, per-call counters...). Tested in `broken.rs`. (The harness cannot name the voice index: the engine does not expose slots; it says "the voice playing that note".)

**3. PNGs.** The one-note/chord PNGs did have voices held; the footer's `fingers 0` is trackpad input, which misled. Added `view-chord-released.png` (voices in release), the hud line names the state, the report prints a `shows:` caption under each PNG, and the doc has a table with that caveat. Looked at `fm/view-one-note.png` and `view-chord-released.png`: 1 and 5 voice dots visible.

**4. Doc + scaffold.** `docs/writing-modules.md`: telemetry read (`ctx.telemetry.words[TEL_VOICE0 + i]`), stepped constructor + const-table pattern + how DSP/view get the index, `VoiceCtx` field table, `Ramp::at` / `EnvBlock` semantics, chunks row, PNG table, commit scope `mod-<name>` (AGENTS.md). Scaffold view reads one telemetry word per voice (bar height); scaffold voice uses `ctx.pitch.at`. Numeric stepped values: not added (API change; see ideas).

**5. Noise.** `just check` = `scripts/check.sh`: one line per step, full output only on failure (`just check-verbose` for all). Output now: `check: fmt ok / clippy ok / test ok (110 passed, 1 ignored, 6s) / all green`. The `block v0.1.6` future-incompat note comes from wgpu 24 -> wgpu-hal -> metal 0.31; no compatible bump exists without moving wgpu (API-breaking for oqo-gfx and the labs), so it is silenced with `[future-incompat-report] frequency = "never"` in `.cargo/config.toml`. Revisit when wgpu is bumped.

**Left:** fm friction items 6, 10 (nits: threshold readability in params output, `Curve::Pow` direction) untouched; stepped numeric values; the harness cannot name a voice index.

## Decisions / feedback
