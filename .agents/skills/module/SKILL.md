---
name: module
description: How to write, check and play an oqo module (instrument/effect/sequencer plugin). Use when asked to "write a module that does X", to add a synth/instrument, or to change a module's params, DSP or view.
---

# Module

Read `docs/writing-modules.md` first (short, task-oriented). The loop:

```
just new-module <name>     # scaffold + register (lowercase, 2-16 chars)
just module <name>         # harness report + PNGs + WAV in scratch/modules/<name>/
just run --module <name>   # play (windowed; --secs N --vol 0.05 to keep it short and quiet)
# sequencers: just new-module <name> --kind sequencer; just run --shape <name> [--play <other>]
just check                 # gate, includes the harness for every registered module
```

Rules that bite:
- Fix harness failures by their message; they say what to do. Never loosen a
  threshold or skip a check to make a module pass: if a check is wrong, say so in
  your track file and tell the lead.
- `process` (and `start`/`reset`) never allocate, free, lock, log or panic.
- **Look at the PNGs** (`read` them) and say what you see. You cannot judge
  sound: give Ed a `just run --module <name>` line plus a short checklist.
- Contract detail: `docs/modules.md` (params §3, voices §6). Reference module:
  `crates/oqo-mod-saw` (instrument), `crates/oqo-mod-chord` and `oqo-mod-arp` (sequencers; writing-modules.md
  section 7). `Kind::Voiced` and `Kind::Sequencer` run in the host.
