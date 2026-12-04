# Gesture lab

> **Status:** done (Ed played it; verdict below). **Branch:** gesture-lab

## Goal
The Phase 1 "hello world": one fullscreen app that plays a synth from the
keyboard grid and drives its params from the trackpad, with a hotkey to flip
between candidate trackpad mappings. Ed plays it and picks a mapping, which
freezes **N, the number of params per module** (roadmap: Hardware-derived
numbers, Trackpad). This is a `prototype` (read the skill): the deliverable is
a decision, but the edges you build here (window keys, multitouch, audio out)
will be lifted into the real app, so keep those modules clean.

**Decision to make:** which trackpad mapping, and N (likely 2–4).

## Building blocks (all on main, reuse; don't rewrite)
- `crates/oqo-io`: input types + JSONL log. Use `Key::is_reserved`: never bind
  Caps Lock/F13 (Ed's text-completion remap, must keep working).
- `crates/lab-input`: MultitouchSupport FFI edge (no permissions needed). Its
  CGEventTap / terminal path is **not** used: it didn't work in Ghostty and
  Ed wants keys from the GUI window instead.
- `crates/lab-audio`: cpal + rtrb engine, sample-accurate events, offline
  render to WAV, `assert_no_alloc` callback, latency report. 64-frame buffer.
- `crates/lab-gfx-wgpu` + `lab-gfxscene`: wgpu character-grid renderer with
  braille dots, glow, edge pulse and headless PNG. Ed loves the look; keep it.
- Lift code into shared lib crates where that's simplest (e.g. make
  lab-gfx-wgpu's renderer a lib), keep the diff to existing crates small.

## Spec (starting point; propose variations)
- Crate `lab-gesture`, launched with `just try gesture`. Fullscreen wgpu
  window. Keys come from the window (winit physical key codes → `oqo_io::Key`
  at the edge, stamped with the host clock on arrival).
- Letter rows are an isomorphic grid (rows a fourth apart), one voice per key,
  polyphonic. Note on key down, off on key up.
- Synth with enough continuous params to test N up to 4–6 (e.g. cutoff,
  resonance, decay, drive, detune, vibrato). Make each param clearly audible.
- Hide the cursor and decouple it from the trackpad while the app is focused
  (`CGAssociateMouseAndMouseCursorPosition(false)` or similar, no permission
  needed). Find out which system gestures still leak (3/4-finger swipes,
  force click) and how to stop them; record findings.
- Mapping variants on number keys (labelled on screen), at least:
  1. 4 vertical strips, relative (endless encoder per strip)
  2. 2 x/y pads (left/right halves), relative
  3. one x/y pad, finger count (1/2/3) selects the param pair
  4. an absolute variant of the best relative one, for comparison
  5. something Ed didn't ask for (e.g. pressure as an extra axis, haptic
     detents via `NSHapticFeedbackManager`, rotation of two fingers)
- The screen shows each param in the same region as its trackpad zone, in the
  spike-gfx style, readable in peripheral vision.
- Record every session to `scratch/gesture-<time>.jsonl` (keys + touches +
  variant switches if needed: propose an oqo-io addition rather than a side
  channel). Replay headless → WAV + PNG frames.
- Helper modes for Ed: rollover/ghosting chord test (move lab-input's chord
  test into the GUI) and a pressure-calibration readout (max raw pressure).

## Done when
- [x] `just try gesture` runs fullscreen with all variants switchable.
- [x] Replay: a recorded log → WAV + PNG headless, asserted in a test with a
      checked-in fixture log (params move as the touches say, notes sound at
      key times).
- [x] Measured key (window event) → samples-to-CoreAudio latency in this file,
      compared with spike-audio's synthetic number; say what's excluded.
- [x] Touch → param update latency/jitter measured and explained.
- [x] System gesture / cursor findings written here.
- [x] Audio callback still allocation-free; no raw platform types past the edges.
- [x] Your recommendation for mapping and N, with reasoning, and a "Try it"
      checklist for Ed (per variant: eyes closed? one hand keys, the other
      params? which param did you lose track of?).
- [x] `verify` skill updated with any new sense (replay → WAV + PNG).

## What was built
`crates/lab-gesture` (lib + bin; throwaway except the edges and the pure modules). Files:
- `edge/keys.rs` winit physical key → `oqo_io::Key`; `edge/cursor.rs` cursor decoupling + guard; `edge/haptic.rs` NSHapticFeedbackManager tick. Multitouch comes from `lab_input::edge::touch` unchanged.
- `session.rs` the whole instrument state as a **pure function of the input log** (`Session::feed(&InputEvent) -> AudioMsg*`). Variant switches are number-key events, so **no new oqo-io record type was needed**: replaying a log reproduces them. Live control thread, offline replay and tests all call this.
- `mapping.rs` the five mappings (pure, unit-tested); `synth.rs` 8-voice synth with six params; `engine.rs` sample-accurate event placement (no alloc); `live.rs` cpal stream + control thread + latency probes; `replay.rs`/`frames.rs` headless WAV + PNG; `ui.rs` Session → grid `Scene`; `demo.rs` fixture generator.
- Small changes elsewhere: `lab-audio` and `lab-gfx-wgpu` became libs (bins unchanged), `lab-gfxscene` exports `put`/`set_dot` and two more mode colours, `oqo_io::LogWriter::flush`, `Rollover: Clone`.

### Controls
Letter rows Q/A/Z = isomorphic fourths grid (Z = C3, row up = +5 st, key right = +1), polyphonic (8 voices), key down = on, key up = off. Number keys 1-5 = mapping (colour of the whole screen changes), `Tab` cycles helpers (rollover test, pressure readout, back to play), `Backspace` resets params, `-`/`=` change relative gain, `Esc` quits. Caps Lock/F13 are dropped at the edge and again in `Session` (`Key::is_reserved`).

Synth params (all 0..1, each with a measured-audible effect, see `synth.rs` tests): CUTOFF 90 Hz..13 kHz (+ a decaying filter envelope), RES (Q 0.3..9), DECAY 0.04..2.9 s (amp + filter sweep + release), DRIVE (post-filter saturation), DETUNE 0..45 cents (two saws), VIBRATO 0..90 cents at 5.5 Hz.

### Mappings (zone chosen at touch-down, so drifting across a boundary doesn't re-route)
1. **STRIPS rel**: 4 vertical strips, finger up/down = encoder; CUTOFF RES DECAY DRIVE. N=4.
2. **PADS rel**: left/right halves, x and y relative: (CUTOFF, RES) and (DECAY, DRIVE). N=4 with 2 fingers.
3. **COUNT pad**: one pad, centroid of all fingers; 1 finger = (CUTOFF, RES), 2 = (DECAY, DRIVE), 3 = (DETUNE, VIBRATO). N=6. 70 ms settle after the count changes so uneven landings don't jerk the value.
4. **STRIPS abs**: as 1 but position = value (jumps on touch).
5. **PAD+ (my wildcard)**: one pad x/y relative = CUTOFF/RES; hardest-finger **pressure** = DRIVE overlay (springs back on release, stored value untouched); two-finger **pinch** distance = DECAY, two-finger **twist** (angle of the line between the fingers, computed from positions because the hardware `angle` is constant) = DETUNE. N=5 from one hand.
Plus `--haptics`: a trackpad tick every time a moved param crosses a 1/10 step (detents), rate-limited to ~25/s. Untested by me (needs fingers).
On screen each mapping draws its params where the finger zone is (strips = columns, pads = x/y boxes with a crosshair at the value, finger rings with pressure-sized radius over the whole pad region), bright when touched.

## Evidence
- `just check` green. Tests: 17 unit (mappings, session, synth incl. "every param audibly changes the sound", chunk independence + no-alloc, UI zone fill) + 7 integration on the fixture (`tests/replay.rs`): fixture not stale; WAV clean (no NaN/denormal, peak 0.05..0.95) and byte-identical for block 256 vs 4096; every key-down lands on exactly its sample and sound starts within the 2 ms attack, exact silence before the first key; params after each drag equal start + travel × gain; a cutoff drag makes the same notes measurably darker; variant switches come from the log; headless PNG frames render and differ over time (skipped if no GPU).
- Headless PNGs of all variants and helper screens were rendered at 1920x1080 and 3024x1964 and looked at (`scratch/gframes`, `scratch/hframes`, not committed): strips fill by value in the right quarter, pads/crosshairs, count panels highlight by finger count, PAD+ bars, chord test (needed/held/extra markers), pressure meter. Fixed from looking: clipped header, crosshair clipped at box edges, legend overlapping the number row.
- Live short runs (windowed and fullscreen, `--secs`, `--vol 0.03`): audio callback ran under `assert_no_alloc` in release for 30 s of events without aborting; window closes itself. Cursor re-association at exit/focus loss/panic is coded (guard + hook) but I cannot observe the cursor from here, so it is unverified by eye. I could not see the fullscreen window (`screencapture` has no permission here), so fullscreen is untested by eye.
- Real multitouch frames did arrive in one live run while the cursor was decoupled (Ed's finger happened to be on the pad: 92 real samples in the log, pressure up to 35 raw), so decoupling does not stop MultitouchSupport.

### Latency (built-in speakers, 44.1 kHz, 64-frame buffer, immediate placement, 28 s `--selftest`, `scratch/latency-selftest.txt`)
Key path = window handler stamps `mach_absolute_time` on arrival → control thread → rtrb ring → audio callback.

| key-down (n=81) | min | p50 | p95 | max (ms) |
|---|---|---|---|---|
| A: stamp → control thread pushed | 0.007 | 0.15 | 0.68 | 1.35 |
| B: ring → callback started (≈ uniform over one 1.45 ms buffer) | 0.02 | 0.61 | 1.35 | 1.42 |
| **ours = A + B + one buffer (samples handed to CoreAudio)** | 1.48 | **2.43** | 3.06 | 3.59 |
| presented (adds HAL safety offset 1.68 ms) | 3.16 | 4.11 | 4.74 | 5.28 |

Spike-audio's synthetic number was p50 2.0-2.2 / max 2.9 (ours) and 3.7-3.9 / 4.6 (presented). Here we are ~0.3 ms (p50) above it: the extra hop from the window thread to the control thread (A, p50 0.15 ms) and a bigger event handler. The roadmap target (<10 ms excluding output device) holds with >3x margin. Adding the HAL device + stream latency (65 + 639 frames = 16 ms on the built-in speakers, reported not measured) gives ~20 ms to analog out.
**Excluded:** keyboard hardware scan, USB/SPI, macOS HID → window-server → winit delivery before our stamp (not measurable without a hardware probe, input spike's territory), DAC/speaker/air. The stamp is taken in `window_event`, not at the HID event time.
- Synthetic touch → param (n=2619, stamped at injection, so it measures only the software path): control thread 0.014 ms p50 (p95 0.035) → callback start p50 0.73 → ours p50 2.20 / p95 2.89 / max 3.11 ms. Params are applied at the start of the next buffer (no sample offset) and then smoothed by a 5 ms one-pole in the synth (`SMOOTH_S`): the audible response is the 2 ms above plus ~5-15 ms of smoothing, a deliberate zipper-noise trade.
- Real-finger numbers (frame arrival − device timestamp, frame interval and jitter) are collected by the app and printed at exit, but I got no clean real-finger run: **waiting on Ed** (his exit report will have them; see Try it). From spike-input: ~126 Hz frames, ~8 ms interval. Expect jitter to be a property of the device/callback, not of our code (control thread adds ~0.02 ms).
- A first version had the control thread at default QoS: p95 of the window→control hop was 1.7 ms and max 3.5 ms. `pthread_set_qos_class_self_np(USER_INTERACTIVE)` brought it to p95 0.68 / max 1.35 (kept).
- Render: windowed frame interval p50 8.4-9.5 ms, p99 14-21 ms (vsync-locked 120 Hz, occasional dropped frames, same as the gfx spike; not a fullscreen measurement).

## Cursor and system gestures (what I know vs what needs Ed)
Verified: `CGAssociateMouseAndMouseCursorPosition(false)` + hidden cursor works without any permission prompt, multitouch frames keep flowing, and we re-associate on focus loss, exit, panic (`just try gesture unlock` is the panic button if a crashed run ever leaves the cursor stuck).
Settings on this Mac (`just try gesture gestures`, read-only): 3- and 4-finger horizontal/vertical swipes, 4/5-finger pinch (Launchpad/desktop), pinch, rotate and **two-finger swipe from the right edge (Notification Center)** are all enabled; tap-to-click is off; force click is on.
Expected, **not yet observed** (needs hands, see checklist):
- Swipes/pinches with 3+ fingers and the right-edge swipe are recognised by the Dock/WindowServer from the HID stream, below anything a normal app can intercept. A fullscreen window does not stop them (three-finger swipe still changes Space / Mission Control). Only a CGEventTap with Accessibility could swallow the resulting gesture events (spike-input's `--grab`, unproven), so I did not build on that.
- Pinch/rotate/scroll with 2 fingers arrive in our window as ordinary events that we ignore; with the cursor hidden and frozen over our window, force click has nothing to look up. The physical click makes the trackpad click sound/haptic and a mouse event we ignore.
- Mitigations in order of preference: (1) design for 1-2 fingers per hand (variants 1, 2, 4, 5 never need 3; **variant 3 does**); (2) keep fingers away from the right edge (strip 4 starts 75% across, so a thumb-side edge swipe is the risk); (3) turn the families off in System Settings → Trackpad → More Gestures (or `defaults write com.apple.AppleMultitouchTrackpad Trackpad…Gesture -int 0` plus the Bluetooth domain, then re-login), which is a user decision I did not make for Ed.
- Cmd+Tab / Cmd+Space are global and still work (good: no trap). Fn is a hardware-level key that winit probably does not deliver (unverified); Caps Lock / F13 are dropped by design.

## Recommendation (provisional, from the design and the numbers; Ed's hands decide)
**Mapping 1 (relative strips), N = 4**, with pressure (the variant-5 trick) kept as an optional *modifier* that never carries a param on its own.
- Four fixed strips are the closest thing to OP-1's four encoders: one param per finger lane, no coupling, a one-to-one match with four screen columns (good for peripheral vision), zone fixed at touch-down so you can drift sideways without re-routing, and only 1-2 fingers so no system-gesture conflicts.
- Relative beats absolute for eyes-free use: no jump on touch-down. Variant 4 exists to let Ed confirm that.
- N=4 because 31 mm strips are about the most a thumb/finger can find blind; N=6 would need ~21 mm strips or a hidden layer (finger count), which breaks "no hidden layers" and needs three fingers (conflicts with system swipes).
- Pads (2) give 4 params with 2 fingers but couple x/y diagonally; worth keeping if Ed prefers fewer fingers. The cost is that you can't move just one param of a pair unless you move exactly along one axis.
- If Ed likes both, a layout of *two strips + one pad* is the natural next experiment, not something I built.

## Try it (for Ed)
```
just try gesture                       # fullscreen, Esc quits. Start with headphones or speakers at low volume (--vol 0.3).
just try gesture --haptics             # same + trackpad ticks on 1/10 steps
just try gesture --windowed --secs 60  # if you want it in a window
just try gesture unlock                # only if the cursor ever stays stuck after a crash
```
Keys: `1`-`5` mapping, `Tab` cycles rollover test → pressure readout → play, `Backspace` resets params, `-`/`=` relative gain, Esc quit. After quitting it prints a latency report and writes `scratch/gesture-<time>.jsonl` (+ `.report.txt`). Send me the report; replay with `just try gesture replay scratch/gesture-<time>.jsonl --wav scratch/x.wav --png-dir scratch/x`.

1. **Does anything work at all?** Letters play notes (Z row lowest). Touch the pad: do the screen zones respond where your finger is, and do you hear each param change? Which param is hard to hear?
2. **Each mapping 1-5, left hand on keys, right hand on pad.** For each: (a) can you do it **eyes closed** after a minute? (b) which param did you **lose track of**? (c) does a finger drifting sideways ever grab the wrong param? (d) fatigue / wrong-feeling gain (try `-`/`=`).
   - 1 strips vs 4 strips-abs: does the jump on touch-down in 4 bother you, or do you prefer knowing exactly where the value is?
   - 2 pads: does the x/y coupling annoy you?
   - 3 count: do 2 and 3 fingers land cleanly? **Do 3-finger gestures leak** (Mission Control / Space switch)? Try a 3-finger swipe and a 4-finger pinch while the app is up.
   - 5 pad+: press harder: does drive follow without effort? twist/pinch two fingers: controllable or just chaotic?
3. **System leaks** (checklist, say what happens): 3-finger swipe left/right/up, 4-finger spread/pinch, 2-finger swipe from the right edge, force click, Cmd+Tab, Cmd+Space. Does the cursor stay frozen and hidden while the window is focused, and come back after Esc or Cmd+Tab?
4. **Tab → rollover test** (about two minutes): follow the prompts; paste the end-of-run report. (Fn probably cannot be tested through a window; modifiers may or may not arrive, tell me which chord rows show 'missing' for a modifier.) Do chords of letters across both hands drop keys?
5. **Tab → Tab → pressure readout**: press as hard as you can, tell me MAX RAW; I will set `--pressure-scale` (default 120 is a guess) and the PAD+ drive range.
6. Latency feel: do notes feel instant? Any clicks/zipper noise when moving a strip fast (synth smooths over 5 ms)? `--haptics`: pleasant or annoying?

## Assumptions
- Letter-row grid uses three rows (Q, A, Z); the number row selects mappings (brief says "letter rows"; the roadmap's number row = tracks). Z = C3 so the range suits a lead/bass synth. Placeholder, not a product decision.
- Params that a mapping doesn't drive keep their last value (persist across mapping switches); `Backspace` resets.
- Relative gain 1.4 value per pad-height of travel (x scaled by the 1.625 pad aspect, so mm move the same both ways) is a guess; adjustable live with `-`/`=`.
- Pressure scale default 120 raw (guess; one light-touch capture saw 0..23, my one real run saw 35, fixture presses up to 60). Logs store **raw** pressure (edge scale 1.0); the mapper scales, so logs replay at any `--pressure-scale`.
- Keys are stamped on arrival in the window handler on the host clock; touch uses the device timestamp (edge falls back to arrival if it is off the host clock). Key placement is immediate (sample 0 of the next buffer), as chosen in spike-audio.
- Fullscreen = winit "simple fullscreen" (no Space transition) with a borderless window, so there is no extra Space to swipe to.
- One colour per mode is all the renderer supports, so params are told apart by position/shape/brightness, not hue. Per-cell colour would need a shader change; I left the look alone because Ed loved it.
- Selftest injects through the real paths (window user-event for keys, the touch channel for touches, id ≥ 9000 marks synthetic) rather than faking at the audio edge.
- The two haptic APIs are called blind (no way to feel them here); a failure returns false and is ignored.
- oqo-io: only added `LogWriter::flush`. Proposal for the lead: none needed for variant switches (derived from keys); consider documenting that logs store raw pressure.

## Decisions / feedback

Ed played all five ("they are all pretty fun!"):

- **Mapping: absolute strips (4) preferred over relative strips (1)**, which
  surprised him. Finger count (3) also worked very well apart from the
  3-finger system gesture. Wildcard (5) was fun, but pressure was unusable.
- **N = 4** (follows from absolute strips; lead's reading, Ed can override).
  Finger count (N=6) stays a candidate if 3-finger system gestures can be
  disabled for the app.
- **Pressure is not a reliable modulator.** Couldn't get it below ~20 raw;
  max ~4000 with a hard push; 0–1000 is the comfortable range. Keep it as an
  optional modifier at most.
- **Haptics work well**, but a click per step is distracting (maybe fine on
  headphones). Idea: one click when a finger is about to cross into another
  lane, instead of value ticks.
- **System still intercepts:** 3-finger swipe up (Mission Control), 4-finger
  pinch in/out, swipe in from the right edge (Notification Center widgets),
  cmd-tab. Want these disabled for oqo only, without changing system settings.
- **Windowing:** default to windowed for now so the Pi terminal stays
  reachable. Esc should release the trackpad/cursor back to the system rather
  than quit.
- **Keyboard rollover:** never more than 6 keys at once; also real ghosting
  on some shapes (rollover report below). Workable if chords come from
  sequencing modules rather than many held keys.

```
ok      left hand home row
ok      right hand home row
DROPPED both hands home row: missing [L, Semicolon] (got 6 of 8)
DROPPED adjacent rows, left (QWER+ASDF): missing [S, D] (got 6 of 8)
DROPPED adjacent rows, right (UIOP+JKL;): missing [J, K, L, Semicolon] (got 4 of 8)
DROPPED three rows block (WER SDF XCV): missing [S, V] (got 7 of 9)
ok      column stack QAZ
ok      diagonal ZSE
ok      bottom row left (ZXCV)
ok      number row (1234)
ok      mixed hands scatter (A E K O)
ok      both hands, 3+3 spread
ok      space + left 3 (A S D)
ok      space + both hands (A D J L)
ok      shift + 3 (A S D)
ok      cmd + option + 2 (A S)
ok      ctrl + shift + 3 (J K L)
DROPPED fn + 3 (A S D): missing [Fn, A] (got 2 of 4)   (fn+A triggered a system shortcut)
```
