# TODO

Issue tracker. The lead session edits this file; workers note new issues in
their track file and the lead copies them here on merge.

## Phase 2: engine + module contract (milestones in roadmap)

- [x] M0: module contract v1 (`docs/modules.md`, `crates/oqo-module`), fit-tested against 8 modules; Ed accepted all recommendations.
- [x] M1: engine skeleton (`just run`): SAW module on the real host, windowed, Esc toggles capture, replay → WAV + PNG; latency unchanged (~2.3ms).
- [x] M2: module authoring workflow: `just new-module`, `just module`, automatic harness in `just check`, `docs/writing-modules.md`. Proven by a fresh agent writing `fm` from the doc alone.
- [x] Ed listened to fm: sounds great.
- [x] M3: ENV page (host ADSR) + shift → SETTINGS (mode, glide, voices, bend); host poly/mono/legato/glide, 3ms steal fade; harness `modes` check.
- [x] Ed tried M3: works; shift-on-ENV stays hold-to-peek.
- [x] MONO voice meter: leftover ringing poly voices now drawn dim + labelled.
- [x] M4: clock + SONG page (tempo strip, tap tempo, key, scale), two sequencer slots, `chord` + `arp` modules, sequencer harness + template.
- [x] Ed tried M4: sounds great.
- [x] Chord: re-voices sounding notes live when params change.
- [ ] Arp first-note lag: tune later (key-sync vs quantise, see what other arps do).
- [x] Trackpad click = the module action (Space kept as alias); a click can't nudge strips; cursor parked in oqo's window so clicks never background it.
- [ ] Ed: try the click (Try it in `plans/click.md`).
- [x] Force-release a sequencer slot's sounding notes on swap (M6).
- [x] M5: modulation: 3 modulator slots, host ROUTING page (shift on modulator page), hold 1/2/3 + strip shortcut, 2D target map + list picker, `lfo` module, modulator harness + template.
- [x] Ed tried M5: works; keep the 2D map, drop the list variant.
- [x] One engine page of 4 params per module (enforced by validate); LFO RATE+SYNC → one RATE with tempo detents.
- [x] Footer fits (test).
- [x] M6: colour/space/glue slots, live click-free swaps (no audio-thread frees), `drive`/`delay`/`glue`, effect harness + template.
- [x] Ed tried M6: no pops on swaps.
- [x] `=`/`-` removed; the M7 picker names the slot.
- [x] LFO RATE: 3/4 and 1/3-bar detents (capture narrowed to 8%).
- [x] LFO: snap glides into the beat phase (60 ms) instead of jumping.
- [x] Reverb (space slot): `reverb` (Dattorro plate, freeze at max DECAY).
- [x] Plaits instrument (`plaits`, vendored MIT Rust port, 24 models, host ENV, poly).
- [ ] Ed: listen to `scratch/dsp/*.wav`, play `just run --module plaits --space reverb` (Try it in `plans/dsp.md`). Plaits HARM/TIMBRE/MORPH change meaning per MODEL: an exception to "a param's meaning never depends on another" (OP-1 does the same); OK?
- [x] Detent strip labels + ticks + haptic click (`--haptics`) for LFO RATE / delay TIME.
- [ ] Ed: try the UX pass (numbered pages, hold 7–9 + strip, palm, detents), see Try it in `plans/ux.md`; LFO snaps in `plans/lfo-tweaks.md`.
- [x] M7: module picker (number key again → cards, audition, lift keeps, Esc restores); `=`/`-` removed; `ModuleDesc::about`.
- [ ] Chord language: multiple held keys = augmentations/inversions (one chord at a time); replaces the dropped ctrl/opt modifiers. Separate track after looper v0.
- [ ] Looper later: arming (first key / input threshold), count-in, takes, patterns/alts/fills (write stories first), drums design, audio tracks, configurable roles.
- [ ] Ed: try M7, see Try it in `plans/picker.md`.
- [x] Tab bar fits in every state (test); page-turn flash.

## Phase 1 polish (from Ed playing the gesture lab)

- [x] Ed tried `--kiosk`: no gesture breaks out; cmd-tab/cmd-H blocked; cmd-Q quits (OK for now).
- [ ] Disable system gestures for oqo only (not system-wide): 3-finger swipe up (Mission Control), 4-finger pinch in/out, swipe in from the right edge (Notification Center), cmd-tab. Investigate kiosk `NSApplicationPresentationOptions`, an active event tap swallowing gesture events while focused (spike-input's `--grab`), others. Unblocks the finger-count mapping.
- [x] Default to windowed (not fullscreen) for now so the Pi terminal stays reachable (M1).
- [x] Esc releases the trackpad/cursor back to the system (toggle) instead of quitting; quit on cmd-q (M1).
- [ ] Haptics: try one click when a finger is about to cross into another lane, instead of a click per value step.
- [ ] Pressure: if used at all, scale 0–1000 raw, optional modifier only.

## Phase 1 ✅

- [x] Gesture lab: absolute strips chosen, N = 4; finger count is the runner-up.
- [x] Pressure calibration: floor ~20, hard max ~4000, comfortable 0–1000.
- [x] Keyboard rollover: max 6 keys, ghosting on some shapes; fn + letter hits system shortcuts.
- [x] Spike: raw multitouch + key capture (`spike-input`): own dlopen FFI, ~126Hz, no permissions. Terminal key capture abandoned (Ghostty), keys move to the GUI window.
- [x] Spike: low-latency audio (`spike-audio`): cpal + rtrb, 64 frames, ~2ms key → CoreAudio.
- [x] Spike: graphics stack (`spike-gfx`): wgpu chosen.
- [x] oqo-io: `Key::F13..F20`, reserved keys (Caps Lock/F13), honest touch field docs.
- [x] Define the first record/replay types (`TouchFrame`, `KeyEvent`) and a log format → `crates/oqo-io` (JSONL, v0).

## Tooling

- [x] `oqo --help`; unknown flags exit 2.

- [ ] Numeric values for stepped params (`Stepped { labels, values }`) so DSP and view share one table.
- [x] Harness for sequencer/effect/modulator kinds (M4–M6).
- [ ] Bump wgpu (silenced `block` future-incompat note in `.cargo/config.toml`).

- [x] `just verify-live` (p50 2.2 ms on this Mac).
- [x] Page-turn feedback (tab flash).

- [ ] Add `sccache` if per-worktree builds get slow.
- [ ] Real-time safety check: `assert_no_alloc` in lab-audio; rtsan for locks/syscalls in Phase 2.
- [x] `just try <name>` convention: runs crate `lab-<name>`.

## more todos

- [x] (UX pass: `--palm auto`, see docs/palm-rejection.md; Ed to try) it's very easy to catch the trackpad with my palm and change parameters 1 and 4 when pressing keys, might need a rethink about absolute positioning and gesture lab.
- [x] (UX pass) while pressure shouldn't control anything it did look cool to have the radius of the touch cursor depend on pressure.
- [x] (UX pass) please remove the border pulsing on the beat, i agree it's nice to have some visual cue of what the tempo is but I think can be added later with some experimentation.
- [x] (UX pass: 1–0 + shift+0) currently you switch between pages with the arrow keys but need to move this to something more like each page having a number. This is important for reducing state that the user has to track (in this case, navigating to page X requires knowing I'm on page Y)
