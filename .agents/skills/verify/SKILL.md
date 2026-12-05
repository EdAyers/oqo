---
name: verify
description: How to check that oqo actually works without hardware or ears - replaying input logs, rendering audio offline and measuring it, screenshotting frames, measuring latency. Use before declaring any task done, and when writing tests.
---

# Verify

> **Living document.** Phase 0 stub: most senses below don't exist yet.
> Whenever you build a new way to observe oqo, add it here (command + what it
> tells you + its limits). Mark each entry ✅ available or 🚧 planned.

The rule: verify the real artifact, not a proxy (prove-it-works principle).
"It compiles" and "the tests I just wrote pass" are not verification on their own.

## Always

- ✅ `just check`: fmt, clippy `-D warnings`, tests. Required before every commit.

## Senses

| Sense | How | Status |
| --- | --- | --- |
| Input replay | ✅ `just try input` records touch/key events at the edge as `oqo_io` types to `scratch/input-<time>.jsonl`. `just try input replay <log> [--rollover]` prints the same summary headless (event counts, touch Hz, field ranges, max keys held, chord report). Tests replay `crates/lab-input/tests/fixtures/sample.jsonl`; regenerate with `lab-input synth <out>`. `just try input doctor` shows device enumeration and permission state. Limits: can't generate real touches/keys headless; real capture needs Ed's hands. Summary/Rollover are pure, reuse them to assert on any log. | ✅ |
| Offline audio | ✅ `just try audio render <log.jsonl> [out.wav]` renders an `oqo_io` log to WAV and prints peak / RMS / NaN / denormal / onsets; `just try audio analyze <wav>` measures any WAV. Tests in `crates/lab-audio/src/offline.rs` show how to assert (onsets within 1 ms of key times, block-size independence, no NaN). Not yet: spectrum. Limit: key events only, `lab-audio` synth only (move to the real engine when it exists). | ✅ (lab) |
| Session replay (WAV + PNG) | ✅ **The real app.** `just replay <log.jsonl> [--wav out.wav] [--png-dir dir --png-every 0.5 --size 1920x1080]` (= `oqo replay`) feeds an input log through the *same* `Session` (keys + touches → commands) and `Engine` (host + SAW module) the live app uses, renders offline (stereo, bit-identical for any callback size) and writes PNG frames of the screen from (session, telemetry snapshot) at log times. Prints peak/RMS/NaN/denormal/onsets/final params/dropped commands. `crates/oqo/tests/replay.rs` replays the checked-in `crates/oqo/tests/fixtures/session.jsonl` (regenerate with `cargo run -p oqo -- synth <out>`; a test fails if it is stale) and shows how to assert on: notes landing on their key sample with the right degree/pitch, params following touches on every page, Esc releasing the trackpad, no allocation in the engine over the whole session (`assert_no_alloc`), PNG strip fill. `replay::run` returns `sent` (what reached the engine, with sample stamps), `snaps` (session + telemetry over time) and the audio, so new tests are a few lines. Logs from live runs land in `scratch/oqo-<time>.jsonl`. **Look at the PNGs** (`read` them): layout/overlap bugs only show there. Limits: PNG test skips without a GPU adapter; touch feel and real device timing need hands. Gotcha: commands are placed on their exact sample only if the engine has not rendered past it, so replay consumes up to a multiple of 64 before pushing (see `Engine::push_command`). | ✅ |
| Module harness | ✅ `just module <id>` (= `oqo-harness <id>`; `--all` for every module) runs the harness for one registered module against the real host, offline: descriptor, output sanity at default/min/max params, every-param-audible sweep (level, spectral centroid, envelope, beating, pitch, wander, width), allocation-free process (counting allocator in `oqo-harness::alloc`: any alloc *or free* fails, reported not aborted), chunk independence at fixed sub-block splits, voices release, **voice modes** (`modes`: poly/mono/legato/glide/steals each checked for NaN, hanging voices, split independence and a click detector = largest sample jump in the first ms after the host moves a sounding voice vs the settled sound before it; `tests/modes.rs` shows it biting on a hard-cut steal via `Engine::set_steal_fade_ms(0)`), CPU per voice, view robustness; writes `scratch/modules/<id>/view-*.png` (the app's own screen for idle / one note / chord with params high; sequencers: silent / playing / params-high / released), `demo.wav` and `modes.wav` (one line of notes in each voice mode). The ENV/SETTINGS host pages are driven headless by `crates/oqo/tests/voices.rs` (keys, shift, strip drags through the real session) which writes frames to `scratch/voices-frames/<module>/`: read them. `crates/oqo-harness/tests/registry.rs` runs it for every entry of `oqo-modules` in `just check`; `tests/broken.rs` shows each check biting on a broken module (a handy pattern to copy for new checks). **Sequencers** (`Kind::Sequencer`) get their own checks (`balanced`, `grid` (notes on the beat grid through a tempo change), `params`, `chunks`, `determinism`, `realtime`, `cpu`, `view`) from `oqo-harness/src/seq.rs`, run in slot 0/1 of the real host with scripted keys/clicks/tempo and read off the engine's note tap (`Engine::enable_tap`); `tests/broken_seq.rs` has a broken sequencer per check. Chord > arp is replayed end to end by `crates/oqo/tests/sequencers.rs` (fixture `sequencers.jsonl`, `oqo synth <out> --seq`; `Replay.tap` = every note the instrument got, with its sample). **Modulators** (`Kind::Modulator`) get `range`, `moves`, `params`, `chunks`, `determinism`, `realtime`, `cpu`, `view` from `oqo-harness/src/modulator.rs`: most drive the module directly (`modulator::drive`: exact control of params, tempo, clicks and how each 64-frame cell is cut), `realtime`/`view`/`demo.wav` run it in the real engine aimed at the saw's CUTOFF; `tests/broken_mod.rs` has a broken modulator per check. **Effects** (`Kind::Effect`) get `output`, `bypass` (MIX 0 = input exactly), `latency` (0 samples), `params`, `tail` (decays under 1e-4 in 8 s; `silent()` never lies), `chunks` (1e-6 under 5 cuts, params sweeping), `determinism`, `realtime` (real engine: swapped in live, played, swapped out, no alloc or free), `cpu`, `view` from `oqo-harness/src/effect.rs` (`effect::drive` = direct driver with a known stereo input); PNGs `view-fx-empty/-page-a/-page-b`, `demo.wav` with a live swap at 2 s; `tests/broken_fx.rs` has a broken effect per check. **Live swaps** are proven in `crates/oqo-engine/tests/swaps.rs` (click detector: largest sample step around a swap vs the signal's own, which must be low, and bites on a hard cut; `assert_no_alloc` over every swap kind, which also forbids frees; replay of the retired modules) and `crates/oqo/tests/effects.rs` (delay echo spacing measured from the audio at several tempos, LFO aimed at the delay's FEEDBK from the map, keys swapping modules during a replay, frames in `scratch/effects/`). Limits: instruments, sequencers, modulators and effects (no raw instruments yet); judges safety and "every knob does something", not sound quality; **read the PNGs**. See `docs/writing-modules.md`. | ✅ |
| Modulation (wobble) | ✅ `crates/oqo/tests/modulation.rs` replays `fixtures/modulation.jsonl` (`oqo synth <out> --mod`: hold 1 + touch CUTOFF, DEPTH, SYNC 1/8, a held note, LFO 2 on RES) through session + engine and **measures the modulation from the rendered audio**: `analysis::brightness_series` (colour over time) + `analysis::dominant_rate` (the strongest periodic component in a Hz range) turn "the cutoff wobbles at the LFO rate" into a number (4.00 Hz for a 1/8 note at 120 BPM). Use the same pair for any "does this param move the sound at rate X" question. `tests/modulation_ui.rs` drives the shortcut, ROUTING, picker (map and list) as pure session logs and writes frames of both pickers to `scratch/picker-map/` and `scratch/picker-list/`. **Gotcha:** the image reader caches by path: when you re-render over the same file names, `rm -rf` the directory first or read a different frame, or you will look at the old picture. | ✅ |
| Module picker | ✅ `crates/oqo/tests/module_picker.rs`: pure key/touch logs through `Session` (`Builder::path` makes a hover path: waypoints, then lift) assert opening, the dwell and the swap gap, lift keeps, Esc / key again restores params and modulator targets bit for bit, EMPTY per slot kind; one replay hops through every slot kind for ~10 s and measures **per slot** the biggest sample step inside a swap's 20 ms fade vs the same sound elsewhere (must stay under 1.5x), a control test shows the same detector biting (6x) when swaps ignore the gap, `assert_no_alloc` around push + process for the whole log, and the exact number of modules returned (`Replay.retired` = loads into occupied slots). Frames for an instrument, effect, sequencer, modulator and empty-slot picker land in `scratch/module-picker/<name>/` (read them; `rm -rf` before re-rendering). Limits: dwell/gap numbers are judged by ear; a cancel inside 25 ms of a load can still click (not guarded). | ✅ |
| Platform boundary | ✅ `crates/oqo/tests/edge_boundary.rs` fails if any crate except `oqo-edge` names winit/cpal/mach/CoreGraphics/`extern "C"` or depends on those crates. | ✅ |
| Session replay (gesture lab) | `just try gesture replay …` still works for the lab (reference only; the app above replaces it). | ✅ (lab) |
| Live latency without hands | ✅ **Real app:** `just run --selftest --secs 25 --vol 0.03 --no-touch --no-log` (windowed by default; quits by itself) injects synthetic keys through the window-event path and synthetic touch frames (id ≥ 9000) into the real session → engine → CoreAudio, and prints the breakdown at exit (stamp → control thread → ring → callback → HAL presents), plus render frame interval and any engine drops. Same method as the lab: `just try gesture --selftest --secs 25 --windowed --vol 0.03 --no-touch --no-log` injects synthetic key events through the window-event path and synthetic touch frames (id ≥ 9000) through the touch channel, and prints the breakdown at exit (stamp → control thread → ring → callback → HAL presents). Real-finger numbers are reported separately and only appear when a finger is on the pad. Excludes OS/HID delivery before the stamp. | ✅ (lab) |
| Live latency gate | ✅ `just verify-live [secs]` (= `scripts/verify-live.sh`, ~10 s, silent): runs `oqo --selftest --secs N --vol 0 --no-touch --no-log`, parses the NOTE-ON `ours` line (stamp → control thread → ring → callback → samples handed over, the roadmap number) and **fails (exit 1) if its p50 is over 4 ms** (`LIMIT_MS=5 just verify-live` to change; typically 2.0–2.5 ms). Exit 3 with a clear message when the live run is unavailable (app exits non-zero, no key samples: locked screen, no audio device); a watchdog kills the app if it outlives `--secs` by 20 s, so it cannot hang. Uses `ours`, not `presented`, because `presented` adds the device's HAL safety offset (about 1.7 ms on the built-in speakers, so it sits near 4.2 ms and says more about the device than the code). Not part of `just check` (needs a screen and audio device). | ✅ |
| Screen | render a frame headless to PNG, or `screencapture -l <windowid> out.png` of the running app; read the PNG | ✅ spike (see below); real app: `just try gesture replay … --png-dir` renders the live UI headless (Phase 1 lab) |
| Latency | ✅ `just try audio latency --buffer 64 --secs 20 [--sched] [--load K]`: synthetic key stamped with mach time → callback → HAL host time, with per-component min/p50/p95/max, xrun count, and HAL latency/safety offset. `just try audio devices` prints HAL numbers. Run on built-in output; use `--vol` to keep it quiet. Limits: HAL device/stream latency is reported, not measured acoustically; excludes keyboard/OS delay before the timestamp. | ✅ (lab) |
| RT safety | `assert_no_alloc` wraps the real audio callback (`oqo-edge::audio`, aborts on allocation *or free*, active in release; the `oqo` binary installs `AllocDisabler`) and the engine tests (`oqo-engine/tests`, `oqo/tests/replay.rs` run a whole session under it). Freeing counts: don't drop a `Vec`/iterator inside the guarded closure. rtsan for locks/syscalls still 🚧 | 🟡 partial |

## Screen sense: headless PNG (✅ from spike-gfx)

```
just try gfx-wgpu   --png scratch/out.png --mode 0 --t 1.51 --size 1920x1080
just try gfx-raylib --png scratch/out.png --mode 0
```

Renders one deterministic frame (time `t`, mode `n`) offscreen and writes a
PNG; open it with the `read` tool and actually look. `t=1.51` is just after a
beat, so the edge pulse is visible. wgpu needs no window at all (offscreen
texture + readback). raylib needs a GL context, so it opens a tiny window and
hides it (a 1920x1080 render texture is what gets exported). Pass `--bench N`
for headless frame time, `--secs N` for windowed frame-interval stats.
Limits: it shows the render path, not what the compositor/display does
(ProMotion pacing, fullscreen); for that use `screencapture -l <windowid>` or
the windowed stats. Pattern for the real app: a `render(scene, t) -> RGBA`
function that is the same code path the window uses, plus a CLI flag.

## Judging a touch filter on Ed's real logs

`just palm scratch/oqo-*.jsonl` replays every recorded log through each `--palm` mode and
prints contacts rejected, palms caught and real drags lost (labels come from the touch data,
not from the mode). `python3 scripts/palm_analysis.py` prints the contact statistics. A
trimmed fixture of real contacts is tested in `crates/oqo/tests/palm.rs`. Same recipe for any
future gesture filter: log first, numbers second, thresholds last. (Logs cut short by a
crash end in half a line: `oqo::load_log_lenient`.)

## What you can't verify

Feel, sound quality, latency *perception*, joy. Don't guess. Give Ed a
`just try <thing>` recipe and a short checklist in your track file's
"Try it" section, and say clearly in your report that it's waiting on him.

## Gotchas

- Raw multitouch (MultitouchSupport) and key capture need macOS permissions
  (Input Monitoring / Accessibility) granted to the terminal running the app.
  If events don't arrive, check permissions before debugging code
  (`just try input doctor`). Trap: a key event tap whose mask includes
  flagsChanged is created even without Input Monitoring and then receives
  nothing; trust `CGPreflightListenEventAccess`, not tap creation. Raw
  multitouch needed no permission in testing.
- Output through Bluetooth adds ~150ms+; measure latency on built-in output
  or wired headphones.
- `screencapture` from an agent shell fails ("could not create image from display") without Screen Recording permission; use the headless PNG path for the screen sense and a `--secs N` flag so a fullscreen app always quits itself.
