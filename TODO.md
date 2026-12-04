# TODO

Issue tracker. The lead session edits this file; workers note new issues in
their track file and the lead copies them here on merge.

## Phase 1: gesture lab + derisk

- [ ] Brief and start the gesture lab track (`plans/gesture-lab.md`), see roadmap Phase 1.
- [ ] Spike: raw multitouch + key capture (`spike-input`): built (own dlopen FFI, CGEventTap); waiting on Ed: permissions, pressure max, rollover test, `--grab`.
- [ ] Spike: low-latency audio (`spike-audio`): built (cpal + rtrb, 64 frames, ~2ms key→CoreAudio); waiting on Ed's ears.
- [ ] Spike: graphics stack (`spike-gfx`): wgpu + raylib built, recommends wgpu; waiting on Ed's look + webview call.
- [ ] Brief gesture lab once spikes merge: lab-input edge + lab-audio synth + chosen renderer.
- [ ] Merge spikes (expect a trivial conflict in `.agents/skills/verify/SKILL.md`).
- [ ] oqo-io v1 from spike-input proposals: `Key::F13..F20`, pressure as raw units, `angle` is constant.
- [x] Define the first record/replay types (`TouchFrame`, `KeyEvent`) and a log format → `crates/oqo-io` (JSONL, v0).

## Tooling

- [ ] Add `sccache` if per-worktree builds get slow.
- [ ] Real-time safety check (rtsan / assert_no_alloc) once there is an audio thread.
- [x] `just try <name>` convention: runs crate `lab-<name>`.
