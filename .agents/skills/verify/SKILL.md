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
| Screen | render a frame headless to PNG, or `screencapture -l <windowid> out.png` of the running app; read the PNG | ✅ spike (see below); real app 🚧 Phase 1 |
| Latency | ✅ `just try audio latency --buffer 64 --secs 20 [--sched] [--load K]`: synthetic key stamped with mach time → callback → HAL host time, with per-component min/p50/p95/max, xrun count, and HAL latency/safety offset. `just try audio devices` prints HAL numbers. Run on built-in output; use `--vol` to keep it quiet. Limits: HAL device/stream latency is reported, not measured acoustically; excludes keyboard/OS delay before the timestamp. | ✅ (lab) |
| RT safety | `assert_no_alloc` wraps the lab-audio callback (aborts on allocation, active in release) and its Synth/Engine tests; rtsan for locks/syscalls still 🚧 Phase 2 | 🟡 partial |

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
