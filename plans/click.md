# Trackpad click = the module action

> **Status:** done, waiting on Ed's Try it. **Branch:** click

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

## Done
- [x] `oqo_io::InputEvent::Click(ClickEvent { t, down })`, logged as `{"click":{"t":..,"down":true}}`. Log stays v1; logs without clicks replay unchanged (all fixtures except `sequencers.jsonl`, which the demo generator now writes with clicks instead of Space: that is also the end-to-end replay test of LATCH).
- [x] Edge (`oqo-edge/window.rs`): winit `MouseInput` Left → click, only while oqo owns the trackpad (focused + captured); a press is always followed by its release (focus loss, uncapture). `--selftest` injects a click every ~700 ms through the same path; the report prints `clicks N`.
- [x] Never to the background: with the cursor decoupled it stays wherever it was, and a click over another window would activate it. On capture the cursor is now parked at the centre of our window (`CGWarpMouseCursorPosition`), so clicks always land on us. (It reappears there when the trackpad is released.)
- [x] Session: click = Space's routing (current sequencer/modulator page's action, else the instrument; picker open = random target). Space stays as an alias; whichever pressed holds it, the other cannot double-press or release it. Footer: `click (space): action`; picker hint `click: dice (space too)`. Click while not captured does nothing (release still goes through).
- [x] A click cannot move a strip value (see Decisions).

## Try it (for Ed)
`just run --module plaits` (or any module), quiet. Checklist:
1. Go to the ARP page (key 2 with `--seq`/default demo track), hold a note key and click: LATCH toggles. Space does the same.
2. Put a finger on a strip, move it to a value you like, then click without moving: the value must not budge (watch the strip). Try pressing hard and sloppily.
3. Click while moving the finger on purpose: it must keep following you.
4. Click anywhere in the window with the trackpad captured: oqo must stay in front (also start oqo with the cursor parked over another app's window first).
5. Esc (release trackpad): click is an ordinary system click again.
Knobs if 2 feels off: `CLICK_LOOKBACK_MS` (80), `CLICK_HOLD_MS` (80), `CLICK_BREAK` (0.08 of pad height) in `crates/oqo/src/session.rs`.

## Assumptions
- Source of the click: the window's mouse button events (winit), not the multitouch stream (its frames carry no button state in our `Touch`). Left button only: two-finger/right click is not an event.
- Force click: not distinguishable from the button event; winit has a `TouchpadPressure` event (stage 2 = force click) that we do not use. Pressure from the multitouch stream is the unreliable thing Ed already found.
- Click in the map picker = random target, the same as Space (the dice), rather than nothing.
- The timestamp is the arrival time at the window on the host clock (like keys), so it lags the actual actuation by a few ms.
- No clicks exist in Ed's logs (Space was the stand-in), so the push was sized from pressure spikes (rise >= 60 within 60 ms, 605 of them in `scratch/oqo-*.jsonl`): y moved by a median ~0.04 and up to ~0.1 of the pad height within 150 ms. Hence the 0.08 break and the look-back/hold design; real numbers need a log with real clicks (record one with the live app: `scratch/oqo-*.jsonl` now holds `click` lines).
- The hold only pins y of fingers already on the pad at press time; a finger put down after the press is free.

## Decisions / feedback
