# Gesture lab

> **Status:** in progress. **Branch:** gesture-lab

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
- [ ] `just try gesture` runs fullscreen with all variants switchable.
- [ ] Replay: a recorded log → WAV + PNG headless, asserted in a test with a
      checked-in fixture log (params move as the touches say, notes sound at
      key times).
- [ ] Measured key (window event) → samples-to-CoreAudio latency in this file,
      compared with spike-audio's synthetic number; say what's excluded.
- [ ] Touch → param update latency/jitter measured and explained.
- [ ] System gesture / cursor findings written here.
- [ ] Audio callback still allocation-free; no raw platform types past the edges.
- [ ] Your recommendation for mapping and N, with reasoning, and a "Try it"
      checklist for Ed (per variant: eyes closed? one hand keys, the other
      params? which param did you lose track of?).
- [ ] `verify` skill updated with any new sense (replay → WAV + PNG).

## Try it (for Ed)
`just try gesture`, then: (fill in)

## Assumptions

## Decisions / feedback
