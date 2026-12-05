# Real DSP: Plaits instrument + a reverb (while Ed is away)

> **Status:** in progress. **Branch:** dsp

Roadmap: "Later: Plaits port and other real DSP, once the workflow is right."
The workflow is now built (M2 harness, picker). Read AGENTS.md,
docs/methodology.md, docs/writing-modules.md (follow it as a module author:
that's also a test of the doc), docs/modules.md (Plaits fit test §13,
amendments, four-params), docs/inspiration/op-1.md ("Thoughtfully limited",
the "twist on the knob" guidance in writing-modules).

1. **`oqo-mod-plaits`** instrument. First check for an existing Rust port of
   Mutable Instruments Plaits (e.g. the `mi-plaits-dsp` crate; check licence,
   no_std/alloc behaviour, real-time safety: no allocation in render) and
   prefer it over porting C++ by hand; record the decision. Four params, one
   page, e.g. MODEL (stepped engines, or a cyclic strip through engines?),
   HARMONICS, TIMBRE, MORPH; decide with the "spend four strips on the
   largest interesting space" rule and record why. Envelope policy: host ENV
   vs Plaits' own LPG (contract fit test said `EnvPolicy::Own`, 1 voice);
   pick what plays best with our voice modes (poly via several Plaits
   voices if CPU allows; measure CPU per voice with the harness). Handle
   Plaits' internal 24-frame block vs our 1..=64 frame calls. A view that
   reflects the current model (telemetry). Passes `just module plaits`.
2. **`oqo-mod-reverb`** space effect: a good-sounding, cheap algorithmic
   reverb (e.g. a Dattorro plate or an FDN), four params (e.g. SIZE, DECAY,
   TONE, MIX), tail reported correctly (`silent()`), passes `just module
   reverb`. Render demo WAVs.
3. Friction log: anywhere the writing-modules doc or harness got in your
   way, list it in this file (the lead fixes docs).

Only add module crates + registry entries (+ Cargo.lock); a parallel
`polish` worker edits the app. Headless verification; listen-worthy WAVs in
`scratch/dsp/` for Ed.

## Try it (for Ed)

## Assumptions

## Friction log

## Decisions / feedback
