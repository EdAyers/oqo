# Envelope page + voice modes (Phase 2, M3)

> **Status:** done, Ed played it.

## Goal
Every `Voiced` instrument with `EnvPolicy::Host` gets the host ENV page
(A D S R on the 4 strips), and shift turns it into the SETTINGS page with
the technical params Ed asked for (OP-1's envelope page + shift). The host
implements the voice modes, so every module gets them for free.

Read: `docs/modules.md` (pages §4, voices §6, amendments), `docs/writing-modules.md`,
`plans/engine.md`, `plans/authoring.md`, `crates/oqo-engine`, `crates/oqo`
(session/ui), `crates/oqo-harness`. Roadmap "Keyboard" (shift = settings
only, ←/→ pages, shift+←/→ host pages) and "Module contract".

## Scope
- **ENV page:** A, D, S, R as host params with sensible curves (ms → s,
  exponential time), shared screen showing the ADSR shape with a live dot
  per voice (telemetry). M1 put an extra filter-amount param on ENV for SAW:
  decide whether that belongs on SAW's engine page instead (contract: ENV is
  host-owned and the same for every module) and record the call.
- **SETTINGS (shift on the ENV page, or shift+←/→ per the contract):**
  voice mode (poly / mono / legato), glide time, voice count (1–8 or 16),
  bend range (unwired, per contract open question 6), maybe velocity
  sensitivity if cheap. Stepped params use relative strips + haptic step per
  contract.
- **Host voice modes:** poly with stealing (oldest / quietest: pick one and
  record why); mono with last-note priority and note memory (releasing the
  top key returns to the still-held one); legato (no envelope retrigger when
  overlapping); glide (portamento through `pitch` ramps; exact, split-
  independent like amendment 5).
- **`EnvPolicy::Own` modules:** no ENV page; SETTINGS minus what doesn't
  apply (contract challenge 3).
- **Harness:** extend it so every module is checked in mono/legato/glide too
  (no hanging voices, no clicks on steal/retrigger: measure discontinuities),
  and add engine tests for note memory, legato and glide timing.
- **Clicks on steal:** voice stealing must fade the stolen voice quickly
  (a few ms) rather than cut it; measure with a click detector in the
  harness (max sample-to-sample jump vs a reference).

## Out of scope
Modulation of ADSR (M5: but ENV values are ordinary host params, so keep
them targetable), sequencers (M4), picker (M7).

## Done when
- [x] ENV + SETTINGS pages work in `just run` for saw and fm; replay → PNG
      looked at for both pages.
- [x] Poly/mono/legato/glide implemented in the host with tests (note memory,
      legato no-retrigger, glide reaches target at the set time, split-
      independence holds).
- [x] Harness runs every module through the voice modes; click detector
      bites on a deliberately hard-cut steal (test).
- [x] docs: proposed contract wording under "Contract changes"; writing-
      modules doc updated if module authors are affected (ideally not).
- [x] Try it checklist for Ed.

## Try it (for Ed)
`just run --module saw` (or `--module fm`; quiet start `--vol 0.2`). Not run live by me (screen was locked): everything below was verified headless, so these are the feel/sound judgements only.

1. **ENV page.** ←/→ to ENV (after the engine pages). Four strips A D S R; the stage shows the ADSR shape, a dot per held note riding it (attack up, decay down, parked on sustain, back down the release). Do the strips feel right (exponential times, 1 ms to 1 s attack, 20 ms to 5 s decay/release)? Does the shape move the way you hear it?
2. **SETTINGS = hold shift on ENV.** Release shift and the page goes back to ENV; a finger you left down keeps its param. Is hold-to-peek right, or do you want shift to latch (toggle)? shift+←/→ from any page jumps to the host pages.
3. **MODE** (strip 1: POLY / MONO / LEGATO, three zones). MONO: hold Z, add A, add Q, then let go of Q then A: the pitch walks back down the held keys (note memory). Every change re-attacks. LEGATO: same, but no new attack while a key stays down. Is "mono re-attacks on the return too" what you want, or should returning to a held key just glide (Minimoog-style)?
4. **GLIDE** (strip 2, 0 to 2 s, finer at the low end). Constant-time portamento: every glide takes exactly GLIDE, whatever the interval (an octave and a second take the same time). Try it in LEGATO (classic) and in POLY (each new voice slides up from the previous note: a smear on chords, say if you hate it). Do you want the one-pole feel (fast start, long tail) instead of linear?
5. **VOICES** (strip 3, 1-8; shows 8 on saw/fm) and stealing: set VOICES to 2 and hold three keys. The oldest held voice fades out in 3 ms, then the new note starts: a click? A slightly late third note (3 ms)? Release a key and press another: a releasing voice is taken first.
6. **BEND** (strip 4) clamps pitch bend; nothing sends bend yet, so nothing to hear.
7. **Screen.** SETTINGS stage: mode name + one-line description, voice slots lit by the sounding voices (dotted = beyond the limit), a step/ramp showing the glide time. Readable at a glance?
8. Listen to `scratch/modules/saw/modes.wav` (and `fm`) from `just module saw`: the same line of notes in poly, mono, legato, mono+glide, legato+glide, 8 s each.

## Assumptions
- **Steal policy: quietest voice in release, else the oldest held** (as the contract's §6 already said). Why: a releasing voice is the least audible loss; among held voices the oldest is the one the player has stopped paying attention to and the most likely to be a sustained drone/chord tone the ear already knows. (Lowest-note or newest-first would cut the melody.)
- **Steal fade = 3 ms linear host gain, then `start()`** on the same instance, with the envelope frozen during the fade. The cost is that a stealing note starts 3 ms late. `Engine::set_steal_fade_ms(0)` (tests only) restores the hard restart so the click detector can be shown biting.
- **Mono re-attacks on every note change including returning to a held key; legato never re-attacks while any key is held.** Chosen so the two modes are distinct and explainable in one line each; Ed may prefer a no-retrigger return in mono (flagged in Try it).
- **Glide is constant-time and linear in semitones, in every mode.** Contract §6 said one-pole; a one-pole never arrives, and a linear segment is the only shape for which "exact, split-independent, reaches the target at the set time" holds with `Ramp`s (the arrival corner is a block split). In poly each new voice glides from the *latest note's* pitch; in mono/legato from the sounding voice's current pitch (so interrupting a glide is smooth). After silence a note still glides from the previous note (always-on portamento). GLIDE range 0-2 s, Pow(2) curve; 0 = off.
- **Mono/legato use voice slot 0**, ignore VOICES. Other still-ringing voices (poly-era, or releasing) are left alone. Switching mode mid-play never kills voices.
- **Note memory = a 16-deep stack** (older ones dropped beyond 16).
- A note released before its voice finished fading out still sounds (attack, then release): nothing is silently dropped.
- **VOICES strip is 1-8** (8 labels so it is an absolute stepped strip, per contract F1) and clamps to the module's `max_voices`; the module's `default_voices` is the starting value. 16 voices is not offered (no module has more than 8; `MAX_TEL_VOICES` is 16 if it is ever needed: it would need a relative strip).
- **BEND** is a stepped range (0,1,2,5,7,12,24 st, default 2); it only clamps `NoteMsg::Bend`, which nothing sends yet (open question 6 stays open). Velocity sensitivity: not built (velocity is fixed 1.0 until a source sends it, and the SETTINGS page is full at 4 strips).
- **Shift = hold-to-peek** SETTINGS on the ENV page (OP-1 style, from the brief); shift+←/→ jumps to the host pages from any page. Not a latch; Ed to judge.
- **Saw's filter-amount param stays on its FILTER page** (relabelled SWEEP, id `env` unchanged). The ENV page is host-owned and identical for all modules, and how far an envelope opens a *filter* is the saw's business.
- ENV segment widths on the shared stage are a perceptual share of the width, not proportional time (a 5 s release would otherwise squash the attack to nothing).
- The host draws the stage on ENV/SETTINGS; the module's own view is not drawn on those pages (no module view hook for host pages).
- Harness click detector: window = first 4 ms after each event where the host moves a sounding voice (3 ms fade + 1 ms; 5 ms for legato), ratio limit 2x vs the settled sound's largest jump just before. Weak for the saw (its wrap edges at default brightness are as steep as a restart: a hard-cut saw steal shows 2.1x vs the fade's 1.3x), strong for sine-ish modules (fm: 11.6x vs 1.0x). It is a floor, not a guarantee; the listen test (`modes.wav`) stays Ed's.


## Contract changes
Folded into `docs/modules.md` as amendments 11-16 and §6 wording (lead: review there). In short:
1. **Glide**: constant-time, linear in semitones (replaces "one-pole in semitone space"); `ctx.pitch.at(i, n)` is exact per frame; modules must derive frequency per frame from it (the saw changed; fm and the template already did). New harness failure if not.
2. **Stealing**: 3 ms fade-out, then `start` on the same instance (harmless for modules; `start` may reset anything).
3. **`VoiceStart.retrigger` is always true**: legato continuation does **not** call `start` (module authors need do nothing, but must keep phases continuous when `ctx.pitch` changes).
4. **Host params** `mode glide voices bend` (SETTINGS page) join `env.a/d/s/r`; SETTINGS is the shift layer of ENV, or an ordinary last page for `EnvPolicy::Own` (one-voice modules: no VOICES strip). `host_params::host_pages(desc)` / `defaults_norm(desc)` are the only places that know.
5. **`VoiceTel.stage`** added (host telemetry 71 → 87 words), `released` is true while stolen.
6. Harness: new `modes` check and `modes.wav`; `Ev::Host` in the rig.
7. Saw's `ENV` strip is now `SWEEP`.
Module authors are affected only by (1) and (3), as notes in `docs/writing-modules.md`.

## Decisions / feedback
- Ed (play-test): all voice/SETTINGS stuff works as far as he can tell. Shift on ENV is hold-to-peek, **must not latch**. FM sounds great.
