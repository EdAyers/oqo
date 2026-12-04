# Spike: raw input (multitouch + keyboard) from Rust

> **Status:** done. **Branch:** spike-input

## Goal
Prove we can get raw trackpad multitouch and every physical key (including
modifiers, cmd and chord shapes) into Rust on macOS, converted at the edge to
the `oqo-io` types (`TouchFrame`, `KeyEvent`) and recorded to an input log.
This is the input half of the Phase 1 gesture lab; the lab will reuse this
edge code. Keep the edge module clean enough to lift; the rest can be rough.

Questions to answer (write the answers in this file):
- Multitouch: which route (own FFI to `MultitouchSupport.framework` vs an
  existing crate vs a vendored OpenMultitouchSupport)? Frame rate, which fields
  are real (pressure? ellipse?), how to normalise pressure to ~0..1, does it
  work while another app is focused, permissions needed.
- Does using the trackpad this way still move the system cursor / trigger
  system gestures, and can we suppress that (e.g. hide/lock cursor, fullscreen)?
- Keys: `CGEventTap` vs a focused NSWindow/winit. Can we capture cmd-combos,
  fn, caps lock, and modifiers alone? Which permissions (Input Monitoring /
  Accessibility)? Map macOS virtual keycodes → `oqo_io::Key` at the edge.
- Built-in keyboard rollover/ghosting: which chord shapes on the letter grid
  (3–4 keys, adjacent rows, across both hands) drop keys? Build a tool so Ed
  can test it in a minute.

## Done when
- [x] A crate (e.g. `crates/lab-input`) with `just try input` that shows live
      touches and held keys in the terminal and writes `scratch/input-<time>.jsonl`
      via `oqo_io::LogWriter`.
- [x] A replay command (e.g. `just try input replay <log>`) prints the same summary
      from a log, headless; a checked-in test replays a small fixture log.
- [x] Platform types never leave the edge module (only `oqo_io` types beyond it).
- [~] Answers to the questions above written here, with measured numbers
      (touch frame rate, field ranges) and how they were measured. Multitouch
      answered from one real capture; keys/rollover/cursor wait on Ed (below).
- [x] A rollover/ghosting test mode + checklist for Ed under "Try it".
- [x] `verify` skill updated with the input record/replay sense.
- [x] Any proposed changes to `oqo-io` types listed under Assumptions (you may
      change them on this branch if needed, keep the diff small).

## Answers

Environment: MacBook, Apple Silicon, macOS 27.2.1 (26B131), run from a pty
without a focused window. Code: `crates/lab-input` (`edge/` is the liftable part).

**Multitouch route: own FFI, `dlopen` of the private
`MultitouchSupport.framework`, no crate.** Loaded with `dlopen`/`dlsym` (no
link-time dependency, no vendored code, ~250 lines incl. tests). Used:
`MTDeviceCreateList`, `MTDeviceIsBuiltIn`, `MTDeviceGetSensorSurfaceDimensions`,
`MTRegisterContactFrameCallback`, `MTDeviceStart`. Per-finger struct is the
96-byte `MTTouch` layout (asserted at compile time). Alternatives not needed:
OpenMultitouchSupport is Swift (extra toolchain) and wraps the same calls.
Risk: private API, can break on any macOS update (it works on 27.2.1 today).
- Device: 1 built-in, surface 124.8 x 76.8 mm (`lab-input doctor`).
- **Frame rate: ~126-129 Hz** (median 126.0, mean 128.9 over 48 frames of one
  real capture; ~8 ms interval). Measured by `summary::Summary::touch_rate`
  (intervals between non-empty frames, gaps >100 ms dropped). One short capture,
  so treat as ~125 Hz; Ed's run gives a bigger sample.
- **Fields real (single light drag):** x,y 0..1 (bottom-left origin, matches
  oqo-io, no flipping needed); `pressure` raw integer-valued 0..23 (one light
  touch), varies smoothly with finger force; `size` ("total") 0.17..0.52;
  `angle` 1.571 constant (=pi/2: orientation is NOT reported on this machine,
  or at least not for a still finger); major/minor 7.2..8.2 / 6.5..7.4 (mm-ish,
  move with contact area).
- **Pressure normalisation: not calibrated yet.** Only a light touch was
  captured, so the max is unknown. The edge divides raw pressure by
  `--pressure-scale` (default 1.0 = raw passthrough). Ed: press as hard as you
  can in the live view and tell me the max `pressure` in the summary (or read it
  from the log) and we set the scale. See "Try it".
- **Permissions:** multitouch frames arrived with Input Monitoring and
  Accessibility both NOT granted, and with no window focused (the process was
  run from a background pty), so MultitouchSupport needs no permission here and
  is focus-independent. Only observed in this one setup.
- **Timestamps:** the edge uses the device timestamp (seconds, `* 1e9`) when it
  is within 1 s of `mach_absolute_time` ns, else arrival time; a counter of
  fallbacks is printed at the end of a live run ("device timestamps off the host
  clock"). I did not get that number (see Try it). Assumption: same clock.

**Keys: `CGEventTap` (session, head-insert), own FFI, on a dedicated thread with
its own CFRunLoop.** Captures keyDown/keyUp/flagsChanged, so modifiers alone,
cmd, fn, caps lock and every chord are visible, independent of which window is
focused. Alternative (focused NSWindow/winit) would miss cmd-combos the system
eats and needs a window; not tried.
- Keycode → `oqo_io::Key` table is `edge/keys.rs::key_from_keycode`; unit tests
  assert it is injective and covers all 78 non-`Other` keys. Auto-repeat
  dropped via the `kCGKeyboardEventAutorepeat` field.
- Modifier up/down comes from the device-dependent per-key flag bits (left vs
  right correct even with both held). Caps Lock reports its *latched state*
  (down when on, up when off), not finger contact: a caveat for instruments.
- **Permission finding (measured, `lab-input doctor`, C probe `/tmp`):** needs
  **Input Monitoring** for the app running it (your terminal). Gotcha:
  `CGEventTapCreate` returns NULL without permission only if the mask includes
  keyDown/keyUp; with `flagsChanged` in the mask the tap is created and silently
  receives nothing. So the edge checks `CGPreflightListenEventAccess()` and
  fails loudly. An *active* tap (needed to swallow events, `--grab`) also needs
  Accessibility. On this run both were NOT granted for the process I ran from, so
  I could not observe real key events (nor post synthetic ones: posting is also
  denied).
- Ed's Mac remaps Caps Lock to F13 (`HIDKeyboardModifierMappingSrc/Dst` in
  ioreg: 0x700000039 -> 0x700000068), so caps arrives as keycode 105 =
  `Key::Other(105)`. Proposal under Assumptions.

**Cursor / system gestures: untested (needs hands).** `--grab` is built for it:
active tap swallowing mouse move/click/drag/scroll and gesture event types
(magnify/rotate/swipe) plus all keys, with a hard time cap (default 120 s, tap
passes everything through after the deadline) and Ctrl+Esc to quit. What is
unknown: whether the Dock's Mission Control / 3-4 finger swipes and App Expose
are suppressed by a session tap (they are recognised below it in the HID
stack, so probably not) and whether the multitouch callback still gets frames
(it should, it is below the event system). Fallback options if they leak:
change the system trackpad gesture settings while running, or a fullscreen app.
Ed's checklist below records what actually happens.

**Rollover/ghosting:** `lab-input --rollover` walks 18 chord shapes (same-row,
adjacent rows, both hands, space/shift/cmd/fn combos). For each it records the
largest set of keys down at once and reports DROPPED (missing keys) or GHOST
(extra keys that appeared). Chords retry once. Replayable: `replay <log>
--rollover` reproduces the report from a recorded key log. Results wait on Ed.

## Try it (for Ed)

First check permissions: `just try input doctor`. If Input Monitoring says NOT
granted, add your terminal in System Settings > Privacy & Security > Input
Monitoring and restart the terminal. (Multitouch works without it.)

1. `just try input`: live view; writes `scratch/input-<time>.jsonl`; quit with
   Ctrl+Esc (Ctrl-C works too). Check:
   - Rest 1..5 fingers: do ids stay put as you drag? Does the dot track where you touch (corner positions)?
   - Press as hard as you can with one finger for a second, then quit. Send me
     the `pressure` max line (that sets the normalisation) and "device
     timestamps off the host clock" (should be 0).
   - Hold cmd, fn, caps lock, shift, ctrl, opt alone: do they light up? Left vs right?
   - Does the cursor still move / do gestures still fire?
2. `just try input --grab --secs 30`: same, but swallowing input (needs Accessibility too).
   Do the cursor and 3/4-finger swipes, pinch, cmd-tab, cmd-space stop affecting the system? Does anything leak? (Ctrl+Esc quits, hard stop after 30 s.)
3. `just try input --rollover`: follow the prompts, ~2 minutes. Paste me the final report.
4. Replay what you recorded: `just try input replay scratch/input-<time>.jsonl [--rollover]`.

## Assumptions
- Frame rate / field ranges come from one short real capture that happened
  while Ed's finger was on the pad during a headless test run; sample is small.
- Device timestamps share the `mach_absolute_time` clock (with arrival-time
  fallback and a counter).
- `oqo-io` unchanged. Proposals for the lead: (a) add `Key::F13..F20` (Ed's
  Caps Lock is remapped to F13, currently `Other(105)`); (b) the `angle` field
  is constant pi/2 on this hardware, consider dropping or documenting it;
  (c) document that `pressure` is device units until the scale is fixed (and
  that Caps Lock is latched state, not a finger).
- Touch id = `MTTouch.identifier` as u32, a contact is live when state is 4
  (making contact) or 5 (touching); hover (3) and breaking/lingering (6-8) are
  not contacts. `Ended` is emitted on the first frame the id stops being live,
  followed by one empty frame, matching the oqo-io doc.
- Only the built-in trackpad is read (external devices ignored when a built-in exists).
- Rollover target "pass" = every key of the chord was down at once at some
  moment; keys pressed sequentially but released before the last doesn't count.
- Replay prints the summary only (no timed playback to the screen).

## Decisions / feedback
- 2026: `just try input doctor` did nothing visible in Ghostty. Ed: don't fight the terminal; capture keys in the GUI window (focused app) instead. Multitouch FFI edge is kept.
- Caps Lock is remapped to F13 system-wide for Ed's text completions. Never change or grab it; oqo treats F13/Caps Lock as reserved.
