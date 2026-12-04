# Explain the Number

- **Write the decision before you run.** Name the result that would change it, and the noise floor. Stop when the run-to-run spread is larger than the effect.
- **Ask "why not double?"** Name the resource or code path that bounds the result, from a profile or counters taken during a run. A guess from reading the code is not a limiter.
- **List what else the number could be measuring** (errors, skipped or cached work, code that never ran, an untuned side, noise, a piece too small to matter) and rule out each one with evidence.
- **Keep the run count, the spread, and the limiter with the number.**

In oqo this applies most to latency (key → sound, touch → parameter) and audio-thread CPU. Say what was measured end to end (e.g. key event timestamp → first non-silent output sample), on which device and buffer size, and what the number excludes (e.g. output device latency).
