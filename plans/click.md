# Trackpad click = the module action

> **Status:** in progress. **Branch:** click

The contract says each module has one action, delivered by the **trackpad
click** (`docs/modules.md` §4 "One action"). Space has been a stand-in since
M4 (arp LATCH, LFO RETRIG, random target in the map picker). Doing the real
click frees Space for transport in Phase 3 (see `plans/looper-design.md` Q3).
Read AGENTS.md, docs/methodology.md, `crates/oqo-io`, `crates/oqo-edge`
(window, cursor capture, kiosk), `crates/oqo` (session, demo, picker),
TODO.md (gesture-lab findings, "clicking seems to send the window to the
background" was an earlier Ed note: make sure a click while captured never
does), the record/replay rule.

## Scope
- Edge: physical trackpad click (press/release) → new oqo-io event
  (e.g. `InputEvent::Click { t, phase }`), logged + replayed. Get it from
  the window's mouse button events while captured (and/or the multitouch
  stream if it exposes the button); decide and record. Force click: ignore
  for now (pressure is unreliable), but note whether it's distinguishable.
- Session: click → the current page's module action (Press/Release), the
  same routing Space uses today; in the map picker the click = random
  target? or nothing (record). Keep Space working as an alias for now (Ed
  decides when transport takes it), mark it in the footer as alias.
- A click must not move strip values (the finger is already on a strip):
  check that the press doesn't jitter the touch into a value change
  (measure from Ed's logs if clicks exist there; otherwise synthesise).
- Tests with replayed logs; JSONL format stays backward-compatible (old logs
  still replay).
- Headless only; a live run short, quiet, always with --secs.

## Try it (for Ed)

## Assumptions

## Decisions / feedback
