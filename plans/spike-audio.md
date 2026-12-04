# Spike: low-latency audio out + key → sound latency

> **Status:** in progress. **Branch:** spike-audio

## Goal
Decide the audio output route (`cpal` vs CoreAudio directly) and prove we can
hit the roadmap target: **key → sound < 10ms excluding the output device**.
Also lay the first stone of the offline-render sense: the same synth code
renders to WAV headless from an input log. This becomes the sound half of the
Phase 1 gesture lab.

Questions to answer (write the answers in this file):
- cpal vs direct CoreAudio (AUHAL): smallest stable buffer size (64? 32?) on
  built-in output, how to request it, glitches/xruns under load.
- Latency breakdown: key event timestamp → audio callback picks it up →
  sample hits the DAC. Use host time from the callback (`mach_absolute_time`
  / AudioTimeStamp) and the device's reported latency + safety offset. Say what
  each number includes and what it excludes (explain-the-number principle).
- How to pass events into the audio thread with no allocation/locks
  (e.g. SPSC ring buffer like `rtrb`), and how to place them sample-accurately.
- Detecting Bluetooth output (to warn).

## Done when
- [ ] A crate (e.g. `crates/lab-audio`) with a tiny synth (e.g. sine/saw +
      envelope) playing notes from keys, `just try audio`.
- [ ] Audio callback is allocation/lock free (document how you know; add
      `assert_no_alloc` or similar if cheap).
- [ ] A measured latency report in this file: buffer size, sample rate,
      device, each component, total; method reproducible via a `just` recipe.
- [ ] Offline render: an `oqo_io` input log (JSONL, see `crates/oqo-io`) →
      WAV, plus a test asserting on it (onset times vs key times, no NaN,
      peak in range). Key input can come from a simple focused window or
      terminal raw mode for now; `spike-input` owns the real key capture, so
      don't go deep there.
- [ ] Recommendation: cpal or CoreAudio, buffer size, ring buffer crate.
- [ ] `verify` skill updated with the offline audio + latency senses.

## Try it (for Ed)
`just try audio`, then: (fill in; e.g. does it feel instant? any clicks?)

## Assumptions

## Decisions / feedback
