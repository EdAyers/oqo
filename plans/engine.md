# Engine skeleton (Phase 2, M1)

> **Status:** in progress. **Branch:** engine

## Goal
The first real (non-lab) oqo: the gesture-lab synth rebuilt as the first
module on the real host, implementing the v1 contract in `docs/modules.md`.
Ed plays it with `just run` (or `cargo run -p oqo`); it should feel like the
gesture lab's mapping 4 (absolute strips), but every layer is the one we keep.

Read `docs/modules.md` (the contract: it's the spec), `plans/roadmap.md`
(Architecture + Phase 2 plan), `plans/gesture-lab.md` (findings, Ed's
verdict), `crates/oqo-module`, `crates/lab-gesture`, `crates/lab-audio`,
`crates/lab-gfx-wgpu`, `crates/oqo-io`.

## Scope
- **Crates** (propose names; suggestion): `oqo-engine` (host: module
  instances, host-owned params + smoothing, voice allocation, a minimal host
  ADSR per voice with fixed defaults, offline render), `oqo-edge` or similar
  (window keys, multitouch, cursor, audio out: lifted from lab-gesture /
  lab-input / lab-audio, not rewritten), `oqo` (the app: surface layer,
  screen, session). `crates/oqo` is currently a placeholder. Labs stay as-is
  (they're reference); don't make the app depend on lab crates: move code.
- **Protocol:** engine ⇄ control messages from the contract (commands in,
  telemetry out) over `rtrb`, in one process. Nothing crosses except the
  protocol types, so a process split later is a transport change.
- **First module:** the gesture-lab synth as a `Voiced` instrument per
  contract §13.1 (its DECAY moves to the host envelope; vibrato per voice).
- **Surface:** 4 absolute strips on the engine page (relative motion only for
  cyclic / many-choice params, per contract). Generic param screen in the
  spike-gfx look: param regions line up with strips. Telemetry-driven view
  hook exists and the synth publishes something simple through it.
- **Keys:** fourths grid in scale degrees with a global scale (fixed default
  key/scale is fine; changing it can wait), ctrl/opt reserved as note
  modifiers, shift reserved for settings, Caps Lock/F13 never bound.
- **Phase 1 polish (from TODO):** windowed by default (`--fullscreen` flag);
  Esc toggles trackpad capture (release cursor to the system / grab again),
  cmd-q quits.
- **Record/replay:** every session logs to `scratch/`; `replay <log>` →
  WAV + PNG frames headless, same code path as live. Checked-in fixture log
  + tests (notes at the right samples, params follow touches, no NaN,
  allocation-free callback under `assert_no_alloc`).
- **Measure:** key → samples-to-CoreAudio latency through the real stack,
  compared with the gesture lab's 2.4ms p50; touch → param likewise.

## Out of scope (later milestones)
Envelope page UI + voice modes (M3), sequencers/clock (M4), modulation (M5),
effect slots (M6), picker (M7), authoring workflow / `just new-module` (M2:
but keep module code obviously templatable). System-gesture suppression
(separate TODO).

## Done when
- [ ] `just run` (add the recipe if missing) starts windowed oqo; synth plays
      from the grid, 4 strips drive its params, Esc toggles capture.
- [ ] Contract implemented as written, or deviations listed under
      "Contract changes" with reasons (the lead updates docs/modules.md).
- [ ] Replay → WAV + PNG test with a fixture; frames looked at.
- [ ] Latency measured and explained; audio callback allocation-free.
- [ ] No raw platform types past the edge crate.
- [ ] `verify` skill updated if senses changed; "Try it" checklist for Ed.

## Try it (for Ed)
(fill in)

## Assumptions

## Contract changes

## Decisions / feedback
