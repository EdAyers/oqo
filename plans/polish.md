# Polish batch (while Ed is away)

> **Status:** in progress. **Branch:** polish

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

## Try it (for Ed)

## Assumptions

## Decisions / feedback
