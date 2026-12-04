# Spike: graphics stack for the character-grid UI

> **Status:** in progress. **Branch:** spike-gfx

## Goal
Decide the graphics stack for oqo's screen: native **wgpu** grid renderer vs
**raylib** (Ed has enjoyed it for visualisations) vs a **webview** (faster UI
hot reload). Use the `prototype` skill: the deliverable is a recommendation
with evidence, not production code.

The look (roadmap "Screen"): fullscreen monospace character grid
(Pragmata Pro-ish; use any installed monospace font if not available),
braille sub-cell dots (2×4 per cell) for smooth animation, glow, full-screen
colour identity per mode, beat pulse on the screen edge. Must run at display
refresh (120Hz ProMotion if possible) with low input→photon latency, and must
render a frame **headless to PNG** (screen sense for agents).

## Done when
- [ ] The same small demo scene (grid of text, an animated braille
      waveform/blob, glow, an edge pulse, colour switch on a number key) built in
      at least 2 of the 3 candidates, each launchable via `just try gfx-<name>`.
- [ ] Each candidate: measured frame time, whether it hits 120Hz, headless PNG
      render (commit a recipe, put PNGs in `scratch/`, look at them yourself),
      build-time/dependency cost, hot-reload story, how easily keyboard events
      can be captured (cmd keys, fullscreen).
- [ ] Recommendation with tradeoffs written here; screenshots referenced.
- [ ] `verify` skill updated with the screen sense (headless PNG recipe).

## Try it (for Ed)
`just try gfx-<name>` for each, then judge: which looks/feels closest to the
vibe? Is the motion smooth? Readable in peripheral vision?

## Assumptions

## Decisions / feedback
