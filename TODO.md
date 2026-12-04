# TODO

Issue tracker. The lead session edits this file; workers note new issues in
their track file and the lead copies them here on merge.

## Phase 1: gesture lab + derisk

- [ ] Gesture lab track (`plans/gesture-lab.md`): wgpu window + multitouch + synth, mapping variants; pick a mapping and freeze N.
- [ ] Pressure calibration: max raw `pressure` on the built-in trackpad (Ed, in the gesture lab).
- [ ] Keyboard rollover/ghosting on grid chord shapes (Ed, in the gesture lab).
- [x] Spike: raw multitouch + key capture (`spike-input`): own dlopen FFI, ~126Hz, no permissions. Terminal key capture abandoned (Ghostty), keys move to the GUI window.
- [x] Spike: low-latency audio (`spike-audio`): cpal + rtrb, 64 frames, ~2ms key → CoreAudio.
- [x] Spike: graphics stack (`spike-gfx`): wgpu chosen.
- [x] oqo-io: `Key::F13..F20`, reserved keys (Caps Lock/F13), honest touch field docs.
- [x] Define the first record/replay types (`TouchFrame`, `KeyEvent`) and a log format → `crates/oqo-io` (JSONL, v0).

## Tooling

- [ ] Add `sccache` if per-worktree builds get slow.
- [ ] Real-time safety check: `assert_no_alloc` in lab-audio; rtsan for locks/syscalls in Phase 2.
- [x] `just try <name>` convention: runs crate `lab-<name>`.
