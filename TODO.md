# TODO

Issue tracker. The lead session edits this file; workers note new issues in
their track file and the lead copies them here on merge.

## Phase 1: gesture lab + derisk

- [ ] Brief and start the gesture lab track (`plans/gesture-lab.md`), see roadmap Phase 1.
- [ ] Spike: raw multitouch via MultitouchSupport from Rust (what crate / FFI, permissions).
- [ ] Spike: low-latency audio out (cpal vs CoreAudio direct) + key → sound latency measurement.
- [ ] Spike: graphics stack for the character-grid UI (wgpu vs raylib vs webview).
- [x] Define the first record/replay types (`TouchFrame`, `KeyEvent`) and a log format → `crates/oqo-io` (JSONL, v0).

## Tooling

- [ ] Add `sccache` if per-worktree builds get slow.
- [ ] Real-time safety check (rtsan / assert_no_alloc) once there is an audio thread.
- [ ] `just try <name>` convention: first recipe lands with the gesture lab.
