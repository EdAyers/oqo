# Spike: raw input (multitouch + keyboard) from Rust

> **Status:** in progress. **Branch:** spike-input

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
- [ ] A crate (e.g. `crates/lab-input`) with `just try input` that shows live
      touches and held keys in the terminal and writes `scratch/input-<time>.jsonl`
      via `oqo_io::LogWriter`.
- [ ] A replay command (e.g. `just try input replay <log>`) prints the same summary
      from a log, headless; a checked-in test replays a small fixture log.
- [ ] Platform types never leave the edge module (only `oqo_io` types beyond it).
- [ ] Answers to the questions above written here, with measured numbers
      (touch frame rate, field ranges) and how they were measured.
- [ ] A rollover/ghosting test mode + checklist for Ed under "Try it".
- [ ] `verify` skill updated with the input record/replay sense.
- [ ] Any proposed changes to `oqo-io` types listed under Assumptions (you may
      change them on this branch if needed, keep the diff small).

## Try it (for Ed)
`just try input`, then: (fill in)

## Assumptions

## Decisions / feedback
