# Spike: low-latency audio out + key → sound latency

> **Status:** done. **Branch:** spike-audio

## Goal
Decide the audio output route (`cpal` vs CoreAudio directly) and prove we can
hit the roadmap target: **key → sound < 10ms excluding the output device**.
Also lay the first stone of the offline-render sense: the same synth code
renders to WAV headless from an input log. This becomes the sound half of the
Phase 1 gesture lab.

Questions to answer (write the answers in this file):
- cpal vs direct CoreAudio (AUHAL): smallest stable buffer size (64? 32?) on
  built-in output, how to request it, glitches/xruns under load.
- Latency breakdown: key event timestamp → audio callback picks it up →
  sample hits the DAC. Use host time from the callback (`mach_absolute_time`
  / AudioTimeStamp) and the device's reported latency + safety offset. Say what
  each number includes and what it excludes (explain-the-number principle).
- How to pass events into the audio thread with no allocation/locks
  (e.g. SPSC ring buffer like `rtrb`), and how to place them sample-accurately.
- Detecting Bluetooth output (to warn).

## Done when
- [x] A crate (e.g. `crates/lab-audio`) with a tiny synth (e.g. sine/saw +
      envelope) playing notes from keys, `just try audio`.
- [x] Audio callback is allocation/lock free (document how you know; add
      `assert_no_alloc` or similar if cheap).
- [x] A measured latency report in this file: buffer size, sample rate,
      device, each component, total; method reproducible via a `just` recipe.
- [x] Offline render: an `oqo_io` input log (JSONL, see `crates/oqo-io`) →
      WAV, plus a test asserting on it (onset times vs key times, no NaN,
      peak in range). Key input can come from a simple focused window or
      terminal raw mode for now; `spike-input` owns the real key capture, so
      don't go deep there.
- [x] Recommendation: cpal or CoreAudio, buffer size, ring buffer crate.
- [x] `verify` skill updated with the offline audio + latency senses.

## Findings

**Decision: cpal 0.18 (CoreAudio backend) + our own small HAL query module; `rtrb` for the SPSC ring; default buffer 64 frames (1.45 ms @ 44.1 kHz), configurable.** Stay on cpal; direct AUHAL would get the same buffer sizes (cpal sets `kAudioDevicePropertyBufferFrameSize` on the same AudioUnit and hands over `mHostTime`). Not worth owning that code unless cpal blocks us.

Machine: MacBook Pro built-in speakers, 44.1 kHz, f32 stereo. HAL: buffer range 14..4096 frames (default 512 = 11.6 ms), device latency 65 frames (1.47 ms), safety offset 74 frames (1.68 ms), output stream latency 639 frames (14.5 ms).

How: `just try audio latency --buffer N --secs 20 [--sched] [--load K]` (synthetic key-downs stamped with `mach_absolute_time` at ring push, picked up by the callback; per-callback and per-event probes streamed back through ring buffers; report printed). Output at `--vol 0.05`. `just try audio devices` prints the HAL numbers.

### Buffer size sweep (immediate placement, 20 s, ~100 events each, no load)
| buffer | frames→ms | xruns | callback run time p50/max | **ours** = event→our samples handed over (p50 / max) | + HAL safety offset (p50 / max) |
|---|---|---|---|---|---|
| 16 | 0.36 | 0 | <1 µs / 5 µs | 0.55 / 0.72 | 2.24 / 2.41 |
| 32 | 0.73 | 0 | <1 µs / 4 µs | 1.13 / 1.45 | 2.81 / 3.13 |
| **64** | 1.45 | 0 | 1 µs / 6 µs | **2.23 / 2.90** | **3.91 / 4.58** |
| 128 | 2.90 | 0 | 1 µs / 11 µs | 4.50 / 5.81 | 6.18 / 7.49 |
| 256 | 5.80 | 0 | 3 µs / 15 µs | 8.40 / 11.6 | 10.1 / 13.3 |
| 512 (default) | 11.6 | 0 | 16 µs / 44 µs | 16.8 / 23.2 | 18.4 / 24.8 |

(ms unless noted; raw output in `scratch/sweep.txt`, not checked in.) Xruns = callback host-time gap > 1.5× nominal. Under 12 busy-loop threads on an 8-core machine, buffers 16 and 64 still showed 0 gaps and unchanged latency (`scratch/load.txt`). The synth is tiny (~1 µs/callback), so this proves the I/O path, not headroom for a real engine: re-run with the real engine's load.

### Latency breakdown, buffer 64, immediate (what each number includes)
Timeline of one key: `t_event` (host ns stamped by the input edge) → **A** ring wait until the callback runs (`now_start − t_event`, ~uniform 0..1 buffer: p50 0.59, max 1.44 ms) → **B** offset of the onset inside the buffer (0 immediate) → we render the buffer → **C** HAL presents buffer's first frame to the device at `mHostTime` (`cb_host − now_start` = 3.13 ms, which equals HAL safety offset 1.68 + one buffer 1.45 to ±0.01 ms) → **D** device latency + stream latency (1.47 + 14.49 = 15.96 ms, HAL-reported, not measured; speaker DSP is a big part) → analog out.
- **ours = A + B + one buffer: p50 2.0–2.2 ms, max 2.9 ms.** Excludes safety offset, device, stream latency. This is the number the roadmap target (<10 ms excluding device) is about: met with >3× margin at 64.
- A+B+C (presented to the device): p50 3.7–3.9 ms, max 4.6 ms.
- A+B+C+D (to analog out, built-in speakers): p50 ~19.7 ms, max 20.5 ms. Excludes DAC/speaker/air and keyboard/OS event delivery before `t_event` (input spike's job).
- Not measured: true acoustic latency. D is what the HAL claims. A mic loopback would verify it; skipped (quiet runs, mic permission). Ed's ears are the check.
- Placement check: in every run the first nonzero output sample sat exactly at the requested sample offset (49/49 etc.), so sample-accurate placement works.
- Note: cpal's own `OutputCallbackInfo.playback` = `callback + buffer + device latency + safety`; measured `cb_host − now` already contains buffer + safety, so cpal's `playback` double counts those. Use `callback` (= mHostTime, same mach clock as `oqo_io::Nanos`) plus HAL numbers from `device.rs`.

### Placement policy: immediate vs scheduled (`--sched`)
- Immediate: event goes to sample 0 of the next buffer. Lowest latency, jitter = ±½ buffer (64: 0..1.44 ms in A).
- Scheduled: event lands at `t + safety + 2 buffers` on an exact sample. Constant latency (64: ours 2.875–2.901 ms, spread 0.03 ms), costs ≈ the immediate worst case.
- Recommendation: **immediate at 64 frames by default** (jitter ≤1.4 ms is below what people notice in note timing, mean is lower); the same machinery supports scheduled for sequencer/recorded playback where regularity beats latency. Offline render is always sample-exact.

### Passing events to the audio thread
`rtrb` SPSC ring (1024 `Msg {t: host ns, key, down}`), popped at callback start; each event gets a target sample index `engine.pos + offset` and `Engine` (fixed 256-slot sorted array, `engine.rs`) splits the buffer at event boundaries. Probes go back the other way through two more rings. No locks, no allocation.
How we know it is allocation-free: the whole callback body runs inside `assert_no_alloc::assert_no_alloc` (default features off, so it is active in release too: allocating aborts). Verified the guard fires by temporarily adding a `Box::new` in the callback (process aborted with "memory allocation failed"), then removed. Unit tests run `Synth`/`Engine` under the same guard. Not covered: cpal's own code and locks in OS calls; rtsan is still Phase 2.

### Bluetooth detection
`device.rs::default_output()` reads `kAudioDevicePropertyTransportType` (`bltn`, `blue`/`blea` = Bluetooth, `usb `, `airp`, `virt`); play/latency print a warning if Bluetooth. Only the built-in path was exercised here (no BT device to test); the four-char codes are from CoreAudio headers.

### Offline render
`just try audio render <log.jsonl> [out.wav]`: key events of an `oqo_io` log → same `Engine`/`Synth` → mono 48 kHz float WAV, printing peak/RMS/NaN/denormal/onsets. `just try audio analyze <wav>`, `gen-log <out>` (demo log), `play --rec <log>` (records the live keys as a log, then render it). Tests (`offline.rs`): onsets within 1 ms of key-down times (arbitrary large `t0`), no NaN/denormal, peak 0.05..0.9, exact silence before a key, tail decays, output byte-identical for block sizes 1/480/4096, JSONL → render → WAV round trip, no-alloc check of the engine.

### Gaps / next
- Key capture here is terminal raw mode (no key-up; auto-release after 250 ms). Replace with `spike-input`'s edge.
- Stdin timestamps are taken after `read` returns, includes terminal/pty delay. Real input latency is spike-input's.
- Audio device change (headphones plugged in): cpal monitors default-output reroutes, but this lab doesn't rebuild stream parameters or re-query HAL; the real engine should.
- Setting the buffer is device-wide: the HAL uses the smallest request among clients, and other apps playing audio may keep us above 64. Check `observed` in the report line.
- Suggested `oqo-io` change: none needed. (Events carry `t` in mach ns, which is what lined up with `mHostTime`.)

## Try it (for Ed)
Headphones or built-in speakers, **not Bluetooth**; keep volume modest.
1. `just try audio play --buffer 64` then tap letter/number rows (Z = C2, each row up +5 semitones; each key lasts 250 ms). Esc quits.
   - Does it feel instant, like an instrument, or is there a lag? Try mashing fast.
   - Any clicks/crackle?
2. Compare buffer sizes: `--buffer 16`, `--buffer 128`, `--buffer 512` (the macOS default). At which one do you start to notice delay? Does 16 or 32 give any benefit over 64?
3. `just try audio play --buffer 64 --sched`: same, with constant-latency placement. Does it feel tighter or laggier than immediate when you play rhythms?
4. Offline check: `just try audio gen-log scratch/demo.jsonl && just try audio render scratch/demo.jsonl scratch/demo.wav && afplay scratch/demo.wav` (seven notes, should sound like the live ones).
5. Optional: `just try audio latency --buffer 64 --secs 20` and send me the report if numbers look off on your machine.

## Assumptions
- Target "<10 ms excluding the output device" = event timestamp → our last sample of the buffer handed to the HAL (A+B+one buffer). The HAL safety offset is listed separately and excluded from "ours" (it is a driver property); including it, 64 frames is still ~4–4.6 ms.
- Built-in output at its native 44.1 kHz for live; offline render at 48 kHz (render rate is independent of the device).
- Fourths key layout (Z = C2, +1 per key right, +5 per row up) is a placeholder; not a product decision.
- Synthetic key events (`latency` mode) stand in for real keys; they are stamped when pushed, so keyboard/OS delay is excluded.
- Float mono WAV (32-bit) so NaN/overs are visible to analysis.
- Used `libc`/`mach2` plus a hand-written CoreAudio FFI for the HAL queries instead of the `coreaudio-rs` crate, to avoid pulling its API surface for 8 property reads.

## Decisions / feedback
- `just try audio play` works for Ed. Approved: cpal + rtrb, 64-frame buffer.
