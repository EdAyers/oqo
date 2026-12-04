# Spike: graphics stack for the character-grid UI

> **Status:** done. **Branch:** spike-gfx

## Decision
Which graphics stack for oqo's screen: wgpu grid renderer vs raylib vs webview.
**Recommendation: wgpu** (details under "Findings"). Webview was not built.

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
- [x] The same small demo scene (grid of text, an animated braille
      waveform/blob, glow, an edge pulse, colour switch on a number key) built in
      at least 2 of the 3 candidates, each launchable via `just try gfx-<name>`.
- [x] Each candidate: measured frame time, whether it hits 120Hz, headless PNG
      render (commit a recipe, put PNGs in `scratch/`, look at them yourself),
      build-time/dependency cost, hot-reload story, how easily keyboard events
      can be captured (cmd keys, fullscreen).
- [x] Recommendation with tradeoffs written here; screenshots referenced.
- [x] `verify` skill updated with the screen sense (headless PNG recipe).

## Try it (for Ed)
```
just try gfx-wgpu
just try gfx-raylib
```
Keys: `1`-`5` colour mode, `f` fullscreen, `esc` quit. Judge:
1. Which looks closest to the vibe (glow, braille dots, edge pulse)? They are
   deliberately near-identical; the soft dot sprite in raylib vs analytic
   discs in wgpu is the main visual difference.
2. Is the motion smooth (waveform scrolling, blob orbiting) in both? Any
   judder you can see that the numbers below don't show?
3. Readable in peripheral vision? (Look away from the screen, glance back.)
4. Does Cmd+key / fullscreen behave acceptably (try Cmd+Q, Cmd+Tab, `f`)?

Headless: `just try gfx-wgpu --png scratch/x.png` (see `verify` skill).

## Findings

Same scene (`crates/lab-gfxscene`, pure data: 96x30 grid, parameter bars,
step sequencer, braille waveform + blob, mode colours) rendered by each
candidate with the same pipeline: scene pass -> half-res separable gaussian
bloom -> composite with vignette, edge pulse. Font: PragmataPro Mono (found in
~/Library/Fonts; falls back to Andale Mono). Machine: M1 Pro, 3024x1964 display.

PNGs (in `scratch/`, not committed): `gfx-wgpu-mode{0,1,3,4}.png`,
`gfx-raylib-mode{0,1}.png`. They look near-identical (looked at both).

| | wgpu 24 + winit 0.30 | raylib 6 (raylib-rs) |
|---|---|---|
| Windowed frame interval, 2560x1600 | 120fps, avg 8.35 ms, p99 8.7 ms in the best run (one run had p99 16.8 ms: dropped frames) | 120fps, avg 8.36 ms, p99 14.3-14.5 ms (a few dropped frames per run, consistent) |
| Headless render (1920x1080, build scene + draw + wait for GPU) | 1.47 ms avg, p99 2.7 | 0.85 ms avg, p99 3.2 (not like-for-like: no swapchain, glFinish vs queue poll) |
| Hits 120Hz ProMotion | yes (Fifo present, Metal) | yes (GL, vsync hint) |
| Headless PNG | true offscreen, no window | needs a GL context: tiny window hidden after init (`.hidden()` at init aborts on macOS) |
| Cold release build of the lab | ~27 s (111 crates) | ~15 s (24 crates, C raylib built via cmake: needs `brew install cmake`) |
| Binary | 5.5 MB | 1.2 MB |
| Lines for the demo | ~600 (Rust) + 100 WGSL | ~300 Rust + 2 small GLSL |
| Hot reload | shaders: easy to add (watch file, rebuild module). Layout/scene code: needs a rebuild, or a scripting layer | same: GLSL via LoadShader from file; no help for scene code |
| Keyboard capture | winit gives logical + physical keys, modifiers, key-repeat flag; Cmd shortcuts reach the app as events (not tested: global Cmd+Tab/Cmd+Q are consumed by macOS; Cmd+Q behaviour not tested) | GLFW: `get_char_pressed` is easy, key codes ok; same macOS limits. Not tested for cmd keys |
| API stability / risk | wgpu API churns every few months (v30 exists; I used 24 for familiarity). Metal backend, long-term safe | uses OpenGL on macOS (deprecated by Apple, still works, translated onto Metal); raylib-rs needs `unsafe` for some things (set a second sampler inside shader mode), image generation helpers are feature-gated off, crate is lower quality |
| Text | had to build own atlas (fontdue) - ~60 lines; full control of cell grid, SDF/dot shaders | built-in `LoadFontEx` + `DrawTextCodepoint`: much less code, but per-cell draw calls (still 0.85 ms) |
| Compute/other | can do GPU particles, compute, offscreen anything | simpler, enough for visualisations |

Caveat on the numbers: windowed intervals are vsync-locked so both read
"120fps"; they say "no sustained misses", not how much headroom there is.
Headless numbers give headroom: both use <1.5 ms of an 8.33 ms budget.
Not measured: input->photon latency (needs a camera or a high-speed method) and
the combined load with the audio engine running.

Webview (wry/WKWebView): not built. Reasoned from knowledge, untested: the best hot
reload (edit HTML/CSS/JS, reload) and a very easy glow/animation story via
CSS/canvas/WebGL, but an extra process/IPC boundary for the record/replay edge,
WKWebView frame pacing/latency on macOS is the least predictable (no
vsync control, extra compositor hop), keyboard focus/shortcut capture is
clunkier, and headless PNG goes through `takeSnapshot` (async, not a pure
function of scene state). It is the one candidate that would be hard to make
satisfy "frame -> PNG is a pure function" and the low-latency goal.

## Recommendation
**wgpu.** Both hit 120Hz and look the same, so the choice is about the
long run:
- The record/replay + headless-PNG requirement is a pure function
  `render(scene, t) -> RGBA` with no window; wgpu does that natively, raylib
  needs a hidden GL window.
- Metal backend, no dependence on deprecated OpenGL; raylib-rs is thinner and
  needed unsafe escapes already.
- The character grid is *our* renderer anyway (instanced cells, atlas, braille
  discs in a shader), so raylib's text/drawing helpers buy us little; wgpu
  makes bloom/glow/pulse passes cleaner and cheaper to extend (e.g. compute
  for waveforms).
- Costs: more code (~2x), longer builds (+12 s cold), and wgpu API churn; pin
  the version.
Choose raylib instead if Ed prefers iterating visualisations quickly with its
immediate-mode API and doesn't mind GL: it is genuinely quicker to write.
The wgpu renderer is small enough that this is a reversible decision: the scene
data (`lab-gfxscene`) is renderer-agnostic, which is the part to keep.

## What waits on Ed
- `just try gfx-wgpu` / `just try gfx-raylib` and the checklist above (feel,
  smoothness, peripheral readability, Cmd-key/fullscreen behaviour).
- Whether to also spike webview (I judged it a poor fit on paper) or go ahead
  with wgpu.

## Assumptions
- Webview not built: "at least 2 of 3" was the bar; reasoning given above.
- Pinned wgpu 24 / winit 0.30 / raylib 6.0.0 (API I know; wgpu 30 is out). Version churn is a finding, not a bug.
- Used `brew install cmake` (needed to build raylib-sys); a system change on this Mac, reversible.
- Font: PragmataPro Mono from ~/Library/Fonts if present, else Andale Mono (`OQO_FONT` overrides). Font files are not committed.
- Shared scene lives in `crates/lab-gfxscene` (a lib, not a lab binary, so no `just try` target). Grid is 96x30 so cells are ~2:3 on 16:9.
- Braille dots are drawn as discs by the renderers (not font glyphs), so no font needs braille coverage.
- Windowed numbers were taken on the 3024x1964 built-in display (2560x1600 default window in render pixels), not fullscreen.
- Frame-time numbers are CPU-side intervals from the app, not GPU timestamps.

## Decisions / feedback
- Ed: gfx-wgpu "looks fantastic". Decision: **wgpu**. Webview not pursued; raylib dropped.
