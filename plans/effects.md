# Effect slots + click-free swaps (Phase 2, M6)

> **Status:** built, waiting for Ed's try-it and the lead's merge. **Branch:** effects

## Goal
Each track gets its effect slots (contract: **colour** then **space**, and
the master a **glue** slot), and modules can be swapped live without clicks
or audio-thread frees. This is what the picker (M7) will stand on.

Read: AGENTS.md, docs/methodology.md, `docs/modules.md` (§2 kinds + signal
path, effect slot property, §9-10 swaps / `Command::Swap`, amendment 7:
**Swap must not free on the audio thread**, M4 item 9: force-release a
sequencer slot's sounding notes on swap, M5 amendments), roadmap
"Modulation" and "Signal model", `docs/writing-modules.md`,
`crates/oqo-engine`, `crates/oqo`, `crates/oqo-harness`, `crates/oqo-modules`.

## Scope
- **Engine:** colour + space slots per track, glue on master; stereo planar
  f32 from the instrument on (the instrument may be mono → host spreads);
  empty slot = bypass, bit-identical to today. Effect params are host-
  smoothed, split-independent (amendment 5), and **targets for modulators**
  (they must appear in the 2D map). Tails: an effect keeps processing after
  notes stop (delay/reverb tails) and reports silence so the host can idle it.
- **Swaps (all slot kinds):** `Command::Swap` builds off-thread, ~20 ms
  equal-power crossfade for instrument/effects, force-release for sequencer
  slots (M4 item 9), lerp for modulators. Old instance goes back via
  `Reply::Retired` and is dropped on the control thread: no free on the audio
  thread (prove with the counting allocator). Params carried across where ids
  match; held notes carried for instruments. Live swap of the instrument too.
- **Temporary selection** until M7: a key cycles the module in the current
  page's slot (pick a free key; record it), plus CLI flags. Ed has asked for
  windowed keys-only; no pointer.
- **Modules** (one engine page of ≤4 params each: Ed's new rule, see
  below): `oqo-mod-drive` (colour: saturation/fold), `oqo-mod-delay`
  (space: TIME stepped divisions synced to clock + FINE? or a single time
  param with tempo detents like the LFO rate redesign, FEEDBACK, MIX/TONE),
  `oqo-mod-glue` (master: a gentle bus compressor/limiter). Reverb only if
  cheap; otherwise a TODO.
- **Authoring:** effect template (`just new-module x --kind effect`), harness
  checks for effects (bypass at mix 0 if it has one, no NaN/denormal, tail
  decays, chunks, realtime, cpu, latency 0, view PNG), each biting on a broken
  module; doc section.
- **Ed's rule (decided now):** every module has exactly **one engine page of
  ≤4 params**. A parallel worker (branch `four-params`) is enforcing it in
  `oqo-module` validate and trimming saw/lfo/chord; don't touch those module
  crates or the validate function; just make your new modules comply.

## Done when
- [x] Effects in `just run` via flags (`--colour/--space/--glue`) and the temporary cycle keys
      (`=`/`-`, Up/Down); replay → WAV + PNG looked at (`scratch/effects/`); delay tail synced
      to tempo measured from audio (`crates/oqo/tests/effects.rs`: 120/90/150/100 bpm, echo
      gaps within 4 ms of the beat).
- [x] Live swaps for every slot kind are click-free (click detector in
      `crates/oqo-engine/tests/swaps.rs`, which also bites on a hard cut) and free nothing on the
      audio thread (`assert_no_alloc` over a run with every swap kind; mutation-checked: dropping a
      retired voice Vec on the audio thread aborts the test).
- [x] Effect params targetable from the 2D map (`an_lfo_can_aim_at_the_delay_feedback...`:
      DELAY column in the picker, the LFO moves FEEDBK's effective value over 0.2 range).
- [x] Harness + template + doc for effects (`effect.rs`, `tests/broken_fx.rs`,
      `oqo-mod-template-fx`, writing-modules.md §9, modules.md "Amendments from M6").
- [x] Contract changes proposed (below, and folded into `docs/modules.md`); Try it for Ed.

## Evidence
- `just check` green (235 tests). New: `oqo-engine/tests/swaps.rs` (10), `oqo/tests/effects.rs` (7),
  `oqo-harness/tests/broken_fx.rs` (12), `tests/template_fx.rs` (2), `targets` remap unit tests.
- Harness on the three modules: every check passes (`just module drive|delay|glue`); cpu
  0.12 % / 0.37 % / 0.08 % of a core (includes the harness's own input generation). The
  checks found real bugs while I wrote them (denormals from decaying filter state in all three,
  now flushed) and one in the driver (stepped params jump per cell).
- Frames I looked at: `scratch/effects/frames/*.png` (DRIVE transfer curve at 30 dB, ECHO with
  echoes on the beat grid and the FEEDBK bead moving under the LFO, GLUE curve with the level
  bead and the GR bar), `scratch/effects/swap-frames/` (the blank slot page, filled pages),
  `scratch/modules/<id>/view-fx-*.png`. Fixed after looking: cramped echo bars, footer text cut off.
- Audio: `scratch/effects/delay-120bpm.wav`, `swaps.wav` (a held note through 6 swaps), and
  `scratch/modules/<id>/demo.wav` (phrase, effect swapped in live at 2 s, then each param).
- Level at defaults vs the dry chord (rms): drive -1.6 dB, delay +0.7 dB, glue -0.6 dB; peaks < 1.
- One live run: `just run --selftest --secs 4 --vol 0.02 --colour drive --glue glue`: started, ran
  the real audio path with swaps injected through the window path (`Down = = Right = =`),
  "modules swapped out and freed off the audio thread: 2", no crash (the live binary aborts on
  an audio-thread alloc/free).

## Try it (for Ed)
```
just run --colour drive --space delay --glue glue --secs 120 --vol 0.1
just run --secs 120 --vol 0.1            # nothing loaded: Down shows the blank slots, = fills them
```
Play chords, then:
1. **Effect pages**: <- -> reach the filled slots' pages (DRIVE, ECHO, GLUE) after the instrument's
   and the sequencers'; **Up/Down** walk the slots colour > space > glue, even empty ones (a blank
   page says so). On a blank page **=** loads the first effect for it, **-** the last; on a filled
   one they cycle through the effects and then empty (bypass).
2. **Click-free swaps**: hold a chord and cycle **=** on an effect page, on the instrument's page
   (saw <-> fm) and on a chord/arp page (`--shape chord --play arp`). Is any swap audible as a click
   or a jump? (The instrument and effects crossfade 20 ms; a delay's old tail is cut, which is by
   design for now.) Sequencer swaps release the old module's notes.
3. **Delay**: TIME strip: do the detents (snap to 1/8, 1/8., 1/4 ... within 3.5 %) feel findable, and is
   the free zone between them useful? Tap the tempo (Tab): do echoes follow? Ping-pong and FEEDBK/TONE
   feel right? MIX is added to the dry.
4. **Drive**: SOFT/HARD/FOLD, DRIVE, TONE; MIX at 0 should be the plain saw. Is the level jump at
   defaults fair?
5. **Glue**: default -8 dB 2:1 should be hard to notice on a chord; THRESH down + RATIO up squashes.
6. **Modulate an effect**: on ECHO hold 1 and touch the FEEDBK strip; the 2D picker (touch TARGET on
   ROUTING) now has a DELAY column. LFO 1 on FEEDBK or TIME (tape wobble through the detents).
7. After `=` on an effect, aim a modulator at it, then `-` it away: the modulator's target should go OFF.

## Assumptions
- **Signal path**: instrument > colour > space > master gain > glue > soft clip. Glue is after the
  gain because the bus level before it is hot (a chord peaks near 2.0 before the gain).
- **Keys**: `=`/`-` swap (next/previous), Up/Down walk the effect slots. Both free (number row is not
  a note row; arrows were unbound). Empty effect slots are blank pages *outside* the ring (so the
  ring and all existing recorded logs are unchanged until an effect is loaded); filled ones are in the
  ring after the sequencer pages. Sequencer and modulator slots cycle among their own kind
  **without** an empty choice, so an empty sequencer slot cannot be filled live (use `--shape/--play`)
  until the picker (M7).
- **Delay TIME** (open question 10, Ed's taste): one continuous param in beats, 1/32 note to a bar,
  magnetic at 15 musical divisions (3.5 %), free between, slewed 60 ms. FINE and SPREAD dropped (one page
  of 4: TIME FEEDBK TONE MIX); the echo is a fixed ping-pong. A FREE-time (ms) delay would be a second module.
- Delay TIME as a param in `Unit::Beats` shows as `0.75b` on the strip; the stage names the division.
- **Param defaults**: drive 12 dB soft mix 100 %; delay dotted eighth, 45 % feedback, 35 % mix; glue
  -8 dB 2:1 250 ms; drive makeup keeps a 0.7-level signal at 0.7 whatever the drive.
- `MAX_SWAP_PARAMS = 12` (3 pages x 4) so the engine's storage does not depend on the four-params rule.
- A second swap of a slot within 20 ms of the first cuts the first fade short (can click; not human speed).
- Equal-power crossfades between correlated signals (effect vs dry, instrument vs instrument at
  the same pitch) bump up to +3 dB mid-fade, as briefed.
- Drive has no oversampling: high DRIVE with FOLD aliases. A 2x oversampler is the obvious upgrade.
- Reverb was not built (not cheap): proposed TODO.
- Effect `silent()` skipping is conservative (`delay` reports silent only after one full trip of the
  longest delay used plus -110 dB), so a held delay line never gets cut.
- The session builds modules for swaps (control thread, `Session::sample_rate` set by live/replay); the
  engine does the same target remap as the session with the same function.
- The harness `cpu` budget for effects is 2 % (stereo); `chunks` tolerance 1e-6.
- The selftest of `oqo` now also injects `Down = = Right = =` through the window path.

## Contract changes
Folded into `docs/modules.md` ("Amendments from M6"); summary for the lead:
1. `Effect::silent(&self) -> bool` (default false).
2. `Command::Swap { track, slot, desc, module, params_norm: [f32; 12], at }` (was `Vec<f32>` and no
   `desc`/`at`), new `Command::Clear { track, slot, at }`; `Command::set_at` covers both.
3. `Slot::Colour/Space/Master` address effect params/actions; `MAX_SWAP_PARAMS`.
4. Target table gains the effect slots (after ENV/GLIDE, before lower modulators);
   `targets::visit` (allocation-free) and `targets::remap_choice`; `Modules` gains `fx`.
5. `Shared.fx`, `fx_params`, `Snapshot.fx`; `Engine::set_effect`, `oqo_engine::slot_seed`,
   `ParamSet::load/freeze`; the instrument's param cell is read in full (16 words).
6. `Track::with_fx`, `Session::with_fx/swap_slot/sample_rate`, `Views.fx/ids`, `Replay.retired`,
   `Sent::Swap/Clear`, `live::spawn_reaper` (the live app must drain `Reply::Retired` off the audio
   thread; the audio callback only polls replies while the ring has room).
7. Open question 9 (effect tails across a swap): still "cut". Question 10: decided as above, pending Ed.

## Decisions / feedback
- Ed: no pops heard on swaps. But `=`/`-` are opaque: he could change modules without understanding which slot changes (it's the current page's slot, unshown). M7 picker must make the target slot obvious.
