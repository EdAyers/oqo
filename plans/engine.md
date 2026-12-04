# Engine skeleton (Phase 2, M1)

> **Status:** done, Ed played it (quick play: no hangs or clicks). **Branch:** engine

## Goal
The first real (non-lab) oqo: the gesture-lab synth rebuilt as the first
module on the real host, implementing the v1 contract in `docs/modules.md`.
Ed plays it with `just run` (or `cargo run -p oqo`); it should feel like the
gesture lab's mapping 4 (absolute strips), but every layer is the one we keep.

Read `docs/modules.md` (the contract: it's the spec), `plans/roadmap.md`
(Architecture + Phase 2 plan), `plans/gesture-lab.md` (findings, Ed's
verdict), `crates/oqo-module`, `crates/lab-gesture`, `crates/lab-audio`,
`crates/lab-gfx-wgpu`, `crates/oqo-io`.

## Scope
- **Crates** (propose names; suggestion): `oqo-engine` (host: module
  instances, host-owned params + smoothing, voice allocation, a minimal host
  ADSR per voice with fixed defaults, offline render), `oqo-edge` or similar
  (window keys, multitouch, cursor, audio out: lifted from lab-gesture /
  lab-input / lab-audio, not rewritten), `oqo` (the app: surface layer,
  screen, session). `crates/oqo` is currently a placeholder. Labs stay as-is
  (they're reference); don't make the app depend on lab crates: move code.
- **Protocol:** engine ⇄ control messages from the contract (commands in,
  telemetry out) over `rtrb`, in one process. Nothing crosses except the
  protocol types, so a process split later is a transport change.
- **First module:** the gesture-lab synth as a `Voiced` instrument per
  contract §13.1 (its DECAY moves to the host envelope; vibrato per voice).
- **Surface:** 4 absolute strips on the engine page (relative motion only for
  cyclic / many-choice params, per contract). Generic param screen in the
  spike-gfx look: param regions line up with strips. Telemetry-driven view
  hook exists and the synth publishes something simple through it.
- **Keys:** fourths grid in scale degrees with a global scale (fixed default
  key/scale is fine; changing it can wait), ctrl/opt reserved as note
  modifiers, shift reserved for settings, Caps Lock/F13 never bound.
- **Phase 1 polish (from TODO):** windowed by default (`--fullscreen` flag);
  Esc toggles trackpad capture (release cursor to the system / grab again),
  cmd-q quits.
- **Record/replay:** every session logs to `scratch/`; `replay <log>` →
  WAV + PNG frames headless, same code path as live. Checked-in fixture log
  + tests (notes at the right samples, params follow touches, no NaN,
  allocation-free callback under `assert_no_alloc`).
- **Measure:** key → samples-to-CoreAudio latency through the real stack,
  compared with the gesture lab's 2.4ms p50; touch → param likewise.

## Out of scope (later milestones)
Envelope page UI + voice modes (M3), sequencers/clock (M4), modulation (M5),
effect slots (M6), picker (M7), authoring workflow / `just new-module` (M2:
but keep module code obviously templatable). System-gesture suppression
(separate TODO).

## Done when
- [x] `just run` (recipe added) starts windowed oqo; synth plays from the grid, 4 strips drive its params, Esc toggles capture. *(Built and run live for 4-25 s windows; the feel of it is Ed's.)*
- [x] Contract implemented as written, or deviations listed under "Contract changes" with reasons.
- [x] Replay → WAV + PNG test with a fixture; frames looked at (see Evidence).
- [x] Latency measured and explained; audio callback allocation-free.
- [x] No raw platform types past the edge crate (enforced by `crates/oqo/tests/edge_boundary.rs`).
- [x] `verify` skill updated; "Try it" checklist for Ed.

## What was built
New crates (labs untouched; nothing depends on a lab crate, code was copied/lifted):

| crate | what |
|---|---|
| `oqo-module` | contract (M0) + `HostTelemetry`, `ModuleEntry.view`, `Command::set_at`, proto re-exported at the root |
| `oqo-engine` | the host. `Engine::new(sr, seed, &ModuleEntry)`, `push_command(Command)`, `process(l, r)`, `poll_reply()`. `ParamSet` (base norm → one-pole smoothing on the base → +modulation hook → map → `Ramp`), host ENV params (`HOST_PARAMS`: ATTACK DECAY SUSTAIN RELEASE), voice allocation (same id → free → steal quietest-in-release → oldest), per-voice host ADSR, master gain + soft clip, seqlock `Cell`s for telemetry (`Shared`/`Snapshot`), `analysis` (WAV, peak/RMS/NaN/denormal, onsets, pitch, brightness), `enable_ftz()` |
| `oqo-mod-saw` | the gesture-lab synth as a `Voiced` module: FILTER [CUTOFF RES ENV DRIVE], OSC [DETUNE VIBRATO]; `desc` / `voice` / `view` / `ENTRY` split is the M2 template. View: filter magnitude curve in braille + a dot per sounding voice on the curve at its pitch (radius = host envelope, brightness = the voice's own level through module telemetry) |
| `oqo-edge` | the only platform crate: window (winit + wgpu surface, keys stamped on the host clock, cursor capture follows `Frontend::wants_capture`, `Injector` for self-test), multitouch (lifted from lab-input), cursor, haptic, cpal audio (`audio::start(buffer, gain, render(l, r, info))`, runs under `assert_no_alloc`), HAL info, host clock, QoS |
| `oqo-gfx` | the wgpu character-grid renderer + `Scene`, headless device and PNG writer (lifted from gfx spike / gesture lab) |
| `oqo` | lib: `session` (surface layer), `ui` (Session + telemetry → Scene), `replay`, `frames`, `live` (control thread, rtrb ring, probes, report), `demo` (fixture generator). bin: `oqo` / `oqo replay` / `oqo synth` / `oqo unlock`. `just run`, `just replay` |

Protocol: control → engine is `Command` over one `rtrb` ring (`live::Wire` = `Command` + latency timestamps, the engine only ever sees `Command`); engine → control is `Reply` plus three latest-value cells (module telemetry, effective param values, host telemetry). Nothing else crosses. Offline replay calls `push_command` directly with `at: Some(sample)`.

Engine timing: rendering runs on a global grid of 64-frame sub-blocks, split further at every pending command time; a small FIFO decouples that from the callback size, so **output is bit-identical for any callback size** (tested: 1, 7, 64, 480, 1000, 4096, 20000) and notes start on their exact sample. Smoothing is `1 - e^(-n/τ)` over the sub-block length, so it is split-invariant too.

Surface (Session): see the module doc in `crates/oqo/src/session.rs`. Z/A/Q rows = isomorphic grid in scale degrees (C minor from C3, key right +1 degree, row up +3), ctrl/opt → `NoteOn.mods`, shift reserved, cmd never plays, ←/→ turn pages (FILTER, OSC, ENV), Backspace resets the page, Esc toggles trackpad capture, cmd-q quits, Caps Lock/F13 dropped. Strips: zone by x at touch-down, absolute (y 0.06..0.94 spans the range); stepped ≤ 8 choices = absolute zones; cyclic and stepped > 8 = relative (gain 1.4 per pad height, no jump on touch-down, cyclic wraps, stepped quantised); a finger keeps its param when the page turns.

## Evidence
- `just check` green after every commit (fmt, clippy `-D warnings`, incl. the replay fixture tests).
- **Replay fixture** `crates/oqo/tests/fixtures/session.jsonl` (649 events, 10.6 s, generated by `oqo synth`, stale-checked). Tests assert: audio clean (no NaN/denormal, peak 0.54), L = R, identical for 5 callback sizes; every note-on lands on `round((t-t0)·sr)` with the right degree (`Z A Q Z D C E S K Z` → 0 3 6 0 5 2 8 4 10 0); first audible sample ≤ 2 samples after (a polyBLEP saw is exactly 0 at phase 0); exact silence before the 4.3 s note; measured pitch of degree 8 = D4's sub-octave within 3 %; params after each drag equal `(y-0.06)/0.88` on FILTER, OSC and the host ENV page; the drag while Esc-released sends nothing; pages turn FILTER→OSC→ENV→FILTER; Backspace resets only the current page; ctrl note carries `Mods::CTRL`, others don't; F13/Caps Lock do nothing; cmd-q quits, cmd never plays; the whole session runs through the engine under `assert_no_alloc` and gives the same audio as the replay path; engine tests for exact-sample start, voice limit + steal order, ADSR + voice freeing, smoothing, scale/bend, drop counters.
- **PNG frames looked at** (`scratch/oqo-frames`, 1920x1080, not committed): FILTER page with chord held (strip fills match values, finger ring on the CUTOFF strip, filter curve moves with the smoothed cutoff, held keys lit), OSC page with only two strips lit and the others as empty frames, ENV page with times formatted (`2ms 592ms 0.12 1.11s`), trackpad-released frame in the grey-white identity with `trackpad OFF  esc: grab`. Fixed from looking: voice dots were too small to see (radius now 2.5 + 4.5·env), a layout where the HUD overlapped the key grid (key grid moved to rows 24-26). The test also decodes two PNGs and asserts the CUTOFF strip region is brighter at 3.0 s than at 0 s.
- **Live runs** (release, built-in speakers, 44.1 kHz, 64-frame buffer, `--vol 0.02-0.03`, windowed and `--fullscreen`, all quit by themselves, no abort from `assert_no_alloc`, cursor re-coupled): 25 s `--selftest` and 8 s `--selftest` with a log; that log replays headless to WAV + PNG (`just replay`). Real fingers/real keys not exercised (no hands).
- **Latency** (25 s `--selftest`, `just run --selftest --secs 25 --vol 0.03 --no-touch --no-log`, software path only; same definitions as the gesture lab: window-handler stamp → control thread → ring → callback → our last sample of the buffer handed to CoreAudio):

| | n | min | p50 | p95 | max (ms) |
|---|---|---|---|---|---|
| note-on, A: stamp → control thread pushed | 73 | 0.006 | 0.14 | 0.64 | 0.94 |
| note-on, B: ring → callback started (≈ U(0, 1.45 ms)) | 73 | 0.075 | 0.64 | 1.30 | 1.42 |
| **note-on ours = A + B + one buffer** | 73 | 1.55 | **2.33** | 3.09 | 3.74 |
| note-on presented (adds HAL safety offset 1.68 ms) | 73 | 3.24 | 4.01 | 4.78 | 5.43 |
| touch → param, ours (synthetic finger) | 2356 | 1.46 | **2.17** | 2.90 | 5.21 |

  Gesture lab: key 2.43 p50 / 3.06 p95, touch 2.20 p50 / 2.89 p95. So the real stack (extra engine layer, host params, real voices) costs nothing measurable: key −0.1 ms, touch ±0. Why it is what it is: ~half a buffer of ring wait (B) + one 1.45 ms buffer + ~0.15 ms thread hop. Param changes then take ≈5 ms more of host smoothing to be heard. Excluded: keyboard/HID/window-server before our stamp, device + stream latency (65 + 639 frames = 16 ms, reported by HAL, not measured), DAC/air. Render frames: windowed p50 8.4 ms / p99 16.8 ms (120 Hz vsync), fullscreen p50 9.0 / p99 25 (4 s, short). Offline: the 10.6 s fixture renders in ~50 ms (≈ 200× real time, ≤ 4 voices).
- **Real-finger numbers** (frame interval, jitter, arrival lag) are collected and printed at exit exactly as in the lab: **waiting on Ed** (his exit report has them).

## Try it (for Ed)
`just run` (windowed; the trackpad is grabbed from the start, Esc gives it back). Quiet start: `just run --vol 0.2`. Log + report land in `scratch/oqo-<time>.jsonl/.report.txt`; `just replay scratch/oqo-<time>.jsonl --wav scratch/x.wav --png-dir scratch/frames` reproduces your session headless.

Checklist (say what feels off, not why):
1. **Keys.** Play the Z / A / Q rows. Scale is C natural minor, row up = +3 degrees (a fourth). Do the notes sit under your fingers like the lab's chromatic grid did, or do you miss the semitones? Chords with 3-6 keys, fast runs: any hanging or missing notes, clicks on stolen voices (more than 8 notes)?
2. **Strips (page FILTER).** Four absolute strips: CUTOFF RES ENV DRIVE. Same feel as lab mapping 4? Any zipper noise or lag when you jump a strip (host smoothing 5 ms, same as the lab)? ENV is new: how far the filter opens on each note (default 2.2 octaves, was baked into DECAY in the lab).
3. **Pages.** ← / → : OSC (DETUNE, VIBRATO), ENV (ATTACK DECAY SUSTAIN RELEASE). Decay left the first page (open question 5): is hunting for DECAY on page 3 painful in play? Is the default envelope (2 ms / 0.8 s to a 0.12 sustain / 0.25 s release) close to what you liked in the lab, or too long/short?
4. **Esc / cmd-q.** Esc → cursor comes back and strips stop moving; Esc → grabbed again; cmd-q quits and the cursor works afterwards (also try closing the window). If the cursor is ever stuck: `cargo run -p oqo -- unlock`.
5. **Screen.** Is the stage (filter curve + dots on sounding voices) readable in peripheral vision? Strips line up with where your fingers are? Header/tabs useful?
6. **Latency.** HUD line shows `key->samples`; exit report prints real-finger frame interval/jitter (the part I could not measure).
7. `just run --fullscreen` once (the 3-finger system gestures still leak, as before).

## Assumptions
- Default scale: C natural minor, base C3 (MIDI 48), Z = degree 0. Fixed; the session sends it as its first command. (`SetScale` exists and works, no UI.)
- Only the Z/A/Q rows play (number row stays free for tracks/presets). Velocity is fixed 1.0.
- Shift is a no-op for now (notes still sound with shift held; ←/→ ignored while shift is held, reserved for host pages). ctrl/opt set `mods` and nothing else yet. cmd never plays; cmd down releases held notes (macOS swallows key-ups under cmd) and cmd+Q quits.
- ENV is a regular page after the engine pages, reachable with ← / → (contract: "ENV is always the page right after the engine pages"). SETTINGS (shift layer: MODE/VOICES/GLIDE/BEND) is not built (M3); voice limit = `default_voices` = 8, always polyphonic, no glide.
- Host ENV semantics: ATTACK is a linear ramp (1 ms-1 s); DECAY and RELEASE are "seconds to fall 60 dB" (0.02-5 s); SUSTAIN 0-1. Defaults 2 ms / 0.8 s / 0.12 / 0.25 s mimic the lab (2 ms attack, decay toward 0.12, short release). The filter sweep uses `ctx.env` (block ramp of the same envelope) × the new ENV param (0-4 octaves, default 2.2 = the lab's fixed 2.2).
- A stolen voice keeps its envelope value and restarts the attack from there (no amplitude jump); the voice keeps filter state but restarts oscillator phases.
- Master stage = gain 0.352 (lab: 0.16 × 2.2) + the lab's soft clip, in the host. Both channels carry the same signal (mono voices).
- RES is plain Q 0.35-9 (exp, default 0.8) shown as `0.80`; there is no `Unit::Q`. Lab defaults were converted (cutoff 1400 Hz, drive 1.54x, detune 9 c).
- Strip y span 0.06..0.94 (the lab's absolute-strip margins). No pressure use. No haptics by default; `--haptics` ticks on each step of a stepped param (unverified, I can't feel it). The lab's "haptic per 1/10 step" idea is not carried over.
- Esc is handled in the Session (it is a key event in the log), so replays reproduce capture toggles; the edge only applies `wants_capture && focused` to the cursor. Not captured ⇒ touch frames are ignored; keys still play. Added beyond the brief: Backspace resets the current page.
- One track, one voiced instrument; `track != 0`, `Swap`, `SetMod`, `Slot::{Sequencer,Colour,Space,Modulator,Master}` commands are counted as dropped (reported via `Reply::Dropped`), never fatal.
- Live commands are sent `at: None` (start of the next sub-block), like the lab's immediate placement; a note can therefore be up to one callback late but never early. Replay uses exact sample stamps.
- Session logs: `scratch/oqo-<unix time>.jsonl`; the old lab logs still parse (same `oqo-io` format) but number-key mapping switches mean nothing now.

## Contract changes (for the lead to fold into docs/modules.md)
1. `ModuleEntry` gains `view: fn() -> Box<dyn View>` (the contract says the module crate exports both halves but `ModuleEntry` had no way to build the view).
2. `ViewCtx` gains `host: &HostTelemetry`; new `HostTelemetry { block, beat, tempo_bpm, held, voices: [VoiceTel; 16], meter }`, `VoiceTel { active, pitch, env, released }`, `MAX_TEL_VOICES` (contract §8 promised generic per-track telemetry but had no type; modules need it to know which per-voice telemetry words are live).
3. Telemetry hygiene rule to add to §8: per-voice words go stale when a voice ends (the voice never learns it was freed under `EnvPolicy::Host`); the host zeroes the module's `Telemetry` only when **all** voices are idle, so views must use `host.voices[i].active` to decide which per-voice words to trust.
4. `Command::set_at(&mut self, Option<u64>)` (re-stamps timed commands; used by replay). Protocol types are re-exported at the `oqo-module` root.
5. Timing, stricter than the contract: the engine splits sub-blocks at **every** command time, not only notes/actions, so `SetParam` also takes effect on its own sample (the contract says "start of the sub-block it falls in"). Rendering is on a global 64-frame grid with a FIFO, so output is independent of callback size; a command stamped inside the FIFO's look-ahead (≤ 63 frames) is applied late, never early (documented on `Engine::push_command`).
6. `VoiceCtx` passed to `Voice::start` has `frames = 0` (no block yet); params/pitch/env are valid (`from == to`).
7. `Command::Swap` as specified cannot be handled without freeing on the audio thread: dropping its `params_norm: Vec<f32>` frees, and `assert_no_alloc` aborts on frees too. For M6: carry the params in the `ModuleInstance` box, or a fixed array, and send everything (new and old module, the Vec) back through `Reply::Retired`. M1 doesn't handle `Swap` (counts it dropped; the live app never sends it).
8. Smoothing is evaluated per sub-block as `1 - e^(-n/τ)` (exact across splits), then the `Ramp` is linear over the sub-block: voices see piecewise-linear param curves, not per-sample exponentials. Fine for ≤ 5 ms smoothing; the §9 "bit-exact chunk independence" test for *modules* (M2 harness) should therefore split sub-blocks at fixed positions, not arbitrary ones (a voice's output depends on where the host splits the 64-frame grid at command times).
9. `Unit` has no way to say "Q" (RES shows `0.80`); `#[non_exhaustive]` makes `Unit::Q` an easy addition if wanted.

## Decisions / feedback

Ed had a quick play: no hanging notes or clicks heard. Merged; the rest of
the Try it checklist can be revisited as later milestones land.
- Platform boundary is now a test (`edge_boundary.rs`), not a convention.
- Ideas I did not build (for the lead to triage into TODO): (a) page-turn feedback / a transient tab flash; (b) `just try`-style per-strip haptics for lane crossings (TODO Phase 1 polish item, still open); (c) the system-gesture suppression TODO is untouched; (d) a scripted `just verify-live` that runs `--selftest` and fails if p50 > 4 ms (the numbers are stable enough to gate on); (e) rtsan for locks/syscalls (the engine takes no locks by construction: `Cell` is atomics; the callback's `rtrb` pop is wait-free; telemetry reads by the UI never block the writer).
