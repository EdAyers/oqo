# Authoring proof: module `fm` (newcomer run)

Result: worked. `fm` (2-op FM, params RATIO stepped 0.5..7, INDEX, FBACK, SNAP) passes `just module fm` and `just check`. Wall time ~5 min (18:30:02 to 18:32), 1 harness failure, 2 compile errors. Live run skipped.

## Friction log
1. 18:30:02 read doc: clear. `just new-module fm` 0.1 s, great.
2. 18:30:29 first build: compile error `cannot index into &Telemetry` in view. Doc §4 says the view reads `telemetry` (your words) but never says it is `ctx.telemetry.words[i]`. Also the scaffold view never reads telemetry, so no example. (low-med)
3. Stepped params: doc shows the `stepped(id,name,&[labels],default_index)` constructor only in a comment. View receives the stepped index as an `f32` in `ctx.params[]`; not stated. I guessed `as usize`. The labels are strings only, so the ratio table has to be duplicated in DSP (`RATIOS`) and the label list. No way to carry numeric values. (low-med)
4. 18:30:31 BSD sed command failed (my error, not the doc).
5. 18:30:33 `chunks` FAIL, 7.5% (limit 3%), "first at 0.502 s". MOST SEVERE. Cause: I used `ctx.env.at(i,n)` (host envelope) to scale the index. The doc §3 tells you to use `ctx.env` "for filter sweeps etc." and the doc's chunks row says the fix is "advance state by ctx.frames". Neither mentions that the host env ramp itself changes with the splits, so any strong, non-linear use of env fails `chunks`. The message's hint list (per-call counters, 64-loops, LFO) is all wrong for this cause. I found it by bisecting: removing feedback did nothing, pitch.to did nothing, snap=0 passed. Then I opened harness checks.rs to read the chunk script (I was stuck on why 0.5 s: it is the chord start). Fix used: my own per-voice exponential decay for the index sweep (state reset in `start`). Cost me ~2 min. The failure message says "first at 0.502 s" but not which note or voice. I had to read the harness to find that 0.5 s = chord onset.
6. The params report is good. Some numbers were hard to read ("brightness 1.28x" passes at SNAP, what is the threshold?). Doc gives the thresholds, OK.
7. View: first draft scatter-dotted waveform was unreadable at ratio 5. Seeing the PNG caught it. That is the doc working. The harness PNG has no held-note voices drawn in "one-note" (fingers 0 in the footer), so I could not confirm my per-voice dots appear. It is unclear if the PNG has voices active at the capture time. (low-med)
8. `just check` outputs a lot (doc-test noise); had to tail. Passing takes ~13 s. A `future-incompat block v0.1.6` warning appears on every cargo run. Noise. (low)
9. Doc "commit `feat(<name>): ...`" vs task/AGENTS Angular `feat(mod-fm)`: inconsistent scope convention. (low)
10. Doc gotcha: ParamDesc has `Curve::Pow` on 0..8 INDEX: not explained which direction "resolution at low end" maps. Worked as expected. (nit)
11. Scaffold's `VoiceCtx.pitch` manual interpolation vs doc's `Ramp::at`: the scaffold voice hand-rolls what `ctx.pitch.at(i,n)` does. Doc says use ramp. Inconsistent. (nit)
12. Needed to open `module.rs` for `Ramp`/`ParamBlock` to check `index()` return types. The doc points there, but it doesn't list the VoiceCtx fields. A one-screen API cheat sheet would remove this. (low)

## Ranked fixes
1. Doc §3 + chunks message: say "the host env ramp is not split-invariant; do not drive audible non-linear things (FM index, waveshaping) from `ctx.env`. Use your own state from `start`, or `ctx.env.to` only for slow/linear scaling". Add an env-specific hint to the chunks failure when output diverges at a note onset. Report the onset (which note) and which split pattern.
2. Doc §4: show reading telemetry in a view (`ctx.telemetry.words[TEL_VOICE0 + i]`) and put one line in the scaffold view.
3. Doc §2: a stepped example, with a note on values (index in DSP via `params.index`, in view as f32 cast). Consider a numeric values table for stepped params (ratio tables).
4. Make the harness PNGs show held notes (voices active) so voice-table drawing can be checked; say in doc what state each PNG captures.
5. Quieter `just check` (summary only); silence future-incompat note.
6. Align the commit scope convention.
