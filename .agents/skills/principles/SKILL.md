---
name: principles
description: Named engineering principles for oqo (adapted from pstack). Use when Ed steers by a principle name ("prove it works", "build the lever", ...), before declaring a task done, when designing core types, debugging, measuring latency/CPU, or when tempted to ask Ed about reversible work.
---

# Principles

One rule per file in `references/`. Read the full file for any principle you
apply, and in your report name the principle and the decision it changed.

| Principle | When | Rule |
| --- | --- | --- |
| [laziness-protocol](references/laziness-protocol.md) | sizing a diff, tempted to add layers | Bias to deletion and the smallest change that solves the problem. |
| [foundational-thinking](references/foundational-thinking.md) | before writing logic | Get the data shape right first; scaffold before features. |
| [experience-first](references/experience-first.md) | product/UX tradeoffs | Delight over implementation convenience; fewer, polished features. |
| [exhaust-the-design-space](references/exhaust-the-design-space.md) | novel interaction or architecture | 2-3 competing prototypes behind a switcher, then decide. |
| [build-the-lever](references/build-the-lever.md) | any non-trivial work | Build the script/tool that does or proves it; it's the artifact a reviewer reruns. |
| [boundary-discipline](references/boundary-discipline.md) | wiring platform/IO | Convert and validate at the edge; trust internal types; keep logic pure. |
| [separate-before-serializing-shared-state](references/separate-before-serializing-shared-state.md) | concurrent writers (threads, agents, files) | Remove the sharing first; serialize only for a real invariant. |
| [test-behavior-not-implementation](references/test-behavior-not-implementation.md) | writing a test | Assert what users of the code observe. |
| [prove-it-works](references/prove-it-works.md) | before saying done | Check the real artifact, not a proxy or "it compiles". |
| [fix-root-causes](references/fix-root-causes.md) | debugging | Reproduce, trace to the first wrong decision, fix there. |
| [explain-the-number](references/explain-the-number.md) | latency, CPU, any measurement | Name what bounds it and what else it could be measuring. |
| [never-block-on-the-human](references/never-block-on-the-human.md) | tempted to ask about reversible work | Proceed, record the assumption, present the result. |
| [encode-lessons-in-structure](references/encode-lessons-in-structure.md) | a correction recurs | Lint, test, script or extension, not more prose. |

Adapted from [pstack](https://github.com/cursor/plugins/tree/main/pstack)
by Lauren Tan, MIT licensed (see `../LICENSE-pstack`).
