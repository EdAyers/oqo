---
name: prototype
description: Build a throwaway prototype to make a design decision cheaply (trackpad mapping, key layout, visual style, how a module sounds, an architecture fork). Use when the task is to decide something by trying it, not to ship code.
---

# Prototype

You own a **decision**, not code. The prototype is a throwaway instrument;
the real build comes after, in a separate task. Adapted from pstack's
prototype playbook.

Speed over polish. Code quality, tests and abstractions don't matter here
(but `just check` must still pass if the prototype lives in the workspace).
Propose variations Ed didn't ask for. Throw an approach away and try another.

1. **Name the decision.** Write it at the top of your `plans/<track>.md`:
   which mapping, which layout, which density, or for an empirical fork which
   behavior or timing. No decision means no prototype; build it properly instead.
2. **Gather prior art** when the design space is open (other instruments,
   apps, papers). Summarize in a few lines with links. Skip if the direction
   is set.
3. **Build it in isolation.** Rust prototypes go in their own crate under
   `crates/lab-<name>` (so they get the same build setup) or in `scratch/` if
   they're truly disposable. Smallest thing that exercises the question.
   Reuse the record/replay boundary types if they exist; don't invent new ones.
4. **Variants behind one switcher.** Each variant is labelled on screen and
   selectable with a hotkey (number keys are natural), so Ed can flip between
   them without restarting.
5. **Observe it yourself first.** For behavior or timing, log and measure
   (see the `verify` skill and the explain-the-number principle). For visuals,
   screenshot each variant. Fix anything obviously broken before handing over.
6. **Hand it to Ed.** Add a `just try <name>` recipe that launches it, and fill
   in "Try it" in the track file: what to do with each variant and what to
   judge (2-5 questions, e.g. "can you do it eyes-closed?"). Ed's verdict goes
   under "Decisions / feedback", and the decision moves into `plans/roadmap.md`
   when the lead merges.

**Report:** the variants, the evidence (measurements, screenshots), tradeoffs,
your recommendation, the `just try` command, and a plain statement that the
code is throwaway.
