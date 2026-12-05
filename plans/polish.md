# Polish batch (while Ed is away)

> **Status:** all six items done (6 needs Ed's hands). **Branch:** polish

Small open items from TODO.md, each its own commit. Ed is away; reversible
calls are yours (record them). Read AGENTS.md, docs/methodology.md, TODO.md.

1. **MONO voice meter bug?** On SETTINGS in MONO the voice meter shows 3
   bars while the label reads "1/8" (see plans/voices.md). Find out: bug or
   showing held keys? Fix so the meter and label agree and are honest.
2. **`oqo --help`** and unknown flags: print usage and exit non-zero instead
   of launching the app (an agent got a hung process from this). Test it.
3. **Tab bar clipping**: `S+0 GLUE` clips when a blank page title is long;
   make the tab bar fit at 1280 wide in all states (test like the footer).
4. **Page-turn feedback**: a brief flash of the newly selected tab (≈150 ms)
   so a page change is visible peripherally. Headless frames show it.
5. **`just verify-live`**: run `oqo --selftest --secs N --vol 0`, parse the
   report, fail if key → CoreAudio p50 > 4 ms; document in the verify skill.
   (It needs an unlocked screen/audio device; if unavailable, it should say
   so clearly and exit non-zero, not hang.)
6. **System gestures (investigate, report):** can oqo suppress 3/4-finger
   swipes, pinch, right-edge swipe, cmd-tab *only while focused*? Try
   `NSApplicationPresentationOptions` (e.g. disable process switching /
   hide dock with fullscreen) and whatever else is safe and reversible
   (never system-wide settings changes, never anything needing sudo). If it
   can only be verified with hands on the trackpad, build it behind a flag
   (`--kiosk`), document exactly what Ed should test, and keep it off by
   default. Make sure the cursor/app always recovers on quit (`unlock`).

Don't touch module DSP crates (a parallel `dsp` worker adds modules).
Headless verification; any live run short, quiet, always with --secs.

## Done
1. **Voice meter**: not a meter bug. After a mode/count change the host leaves already-sounding poly voices alone (they die with their keys) and the meter drew them. Now they are dimmer and the label says `VOICES 1/8 (+2 still ringing)`. Test: `voices_label_counts_leftover_voices`.
2. **CLI**: `--help`/`-h`/`help` print usage (exit 0); unknown flags, leftovers, missing or unparsable values print the error + usage and exit 2 before anything launches. `crates/oqo/tests/cli.rs` (runs the binary, 20 s watchdog).
3. **Tab bar**: `ui::tab_row` + `fit_tabs` shorten the longest titles until the row fits (selected tab last, min 3 chars). Test walks every page of full/empty/each-instrument tracks; it fails (99 of 96 cols) with the fit disabled.
4. **Page-turn flash**: new tab brighter (up to 2.0 vs 1.0) and the `=` rule above it lit, fading over 150 ms; detected from the frame clock in `Views::turn`. `crates/oqo/tests/page_flash.rs` measures glyph levels through a key log and writes `scratch/page-flash/`.
5. **`just verify-live [secs]`**: `scripts/verify-live.sh`. Real run here: p50 2.2 ms ok; `LIMIT_MS=1` fails with exit 1. Exit 3 when unavailable. In the verify skill.
6. **`--kiosk`** (off by default): `crates/oqo-edge/src/kiosk.rs`. Layer 1 `NSApplication.presentationOptions` = hide Dock + menu bar, disable process switching (cmd-tab) and cmd-H, applied only while the window is focused, cleared on blur, quit, panic. Layer 2 an active event tap swallowing cmd-tab and gesture event types (magnify/rotate/swipe/begin/end) while focused; needs Accessibility, skipped with a message if the terminal lacks it (it does here, so layer 2 is **untested live**). Force-quit and session termination are never disabled; cmd-q and Esc pass. Nothing is a system setting; all of it dies with the process. Headless: the swallow predicate and the "never blocks force quit" invariant are unit-tested; a 4 s `--kiosk` run started and exited cleanly.

## Try it (for Ed)
System gestures, `just run --kiosk` (windowed, quiet: add `--vol 0.1`). Try each with oqo focused, and say what still escapes:
- 3-finger swipe up (Mission Control), 3/4-finger swipe left/right (Spaces), 4-finger pinch in/out (Launchpad / desktop), swipe in from the right edge (Notification Center), cmd-tab, cmd-H.
- Expect (my guess): cmd-tab and cmd-H blocked (presentation options); the Dock/menu bar hidden; the multi-finger swipes probably still work because the Dock reads them from the multitouch stream. If they do, the next idea is a hot-path approach through the raw multitouch device (`MTDeviceStop` / device-level suppression) which I did not try as it is not obviously reversible.
- With Accessibility granted to your terminal (System Settings > Privacy & Security > Accessibility), the startup line says "event tap on"; then cmd-tab and pinch/rotate events should be swallowed as well. Without it, only the presentation options apply.
- Recovery: cmd-q quits and everything resets; if the cursor is stuck, `oqo unlock` in another terminal.
- Also try without `--kiosk`: nothing should change from before.
Other items need no hands: the SETTINGS label (MONO with keys held through a mode switch), the page flash (press 1..0 and watch the tab), `just verify-live`.

## Assumptions
- Meter: showing leftover voices dimmer + a label note is the honest fix; I did not make the host kill them on a mode switch (voices.md decided "never kills voices").
- `--help` exits 0 on stdout; errors exit 2 (not 1) so scripts can tell a usage error from a runtime one.
- Tab fit truncates titles (e.g. `COLOU`) rather than dropping tabs or reducing gaps; fine at 96 columns, revisit if titles get nicer abbreviations.
- Flash is a brightness burst on the tab + rule (the cell renderer has no background fills).
- verify-live uses the NOTE-ON `ours` p50 (the roadmap's ~2.3 ms number), not `presented`, which includes the device's safety offset and sits near 4.2 ms on the built-in speakers.
- Kiosk hides the menu bar too (brief said hide dock); `DisableForceQuit` deliberately not used.

## Decisions / feedback
