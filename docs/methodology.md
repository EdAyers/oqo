# How we build oqo

A local dev cycle: Ed plus a few Pi sessions on one Mac. No cloud, no
orchestrator. Start small and only automate what hurts. Inspired by
[pstack](https://github.com/cursor/plugins/tree/main/pstack) (principles,
playbooks) and Ed's earlier agent-farm sketch (memory lives in git, agents
don't block on the human), but deliberately much smaller.

## Roles

- **Lead session**: Ed + an agent, running in `~/oqo` on `main`. Owns
  `plans/roadmap.md` and `TODO.md`, writes briefs, reviews and merges
  workers' branches. Only the lead commits to `main`.
- **Workers**: Pi sessions each running in their own worktree at
  `../oqo-wt/<slug>` on branch `<slug>`. Start with one or two at a time.
  Pi's project trust is per directory, so `/trust` once in `~/oqo` and once
  in `~/oqo-wt` (the closest saved parent decision applies) so worktrees load
  the project skills and extensions. The `notify` extension puts the
  directory name in the notification, so you can tell which worker finished.
- **Subagents** (`.pi/extensions/subagent`): short-lived, fresh-context helpers
  spawned from inside a session. Use `scout` for recon and `reviewer` for a
  second opinion before merging. Project agents live in `.pi/agents/`, so call
  the tool with `agentScope: "project"`.

## Where state lives

| What                                | Where                                 | Who writes                                    |
| ----------------------------------- | ------------------------------------- | --------------------------------------------- |
| Design, decisions, phase status     | `plans/roadmap.md`                    | lead only                                     |
| Issue list                          | `TODO.md`                             | lead only                                     |
| Per-track working doc               | `plans/<track>.md`                    | the worker that owns the track, on its branch |
| Evergreen docs (how things work)    | `docs/`                               | anyone, via a branch                          |
| Ed's writing                        | `docs/inspiration/`                   | Ed only                                       |
| Throwaway prototypes, logs, renders | `scratch/` (gitignored)               | anyone                                        |
| Pause/resume notes                  | `plans/<track>.md` → "Resume" section | worker                                        |

Coordination is through files in git, never through agents talking to each
other. Each worker writes only its own track file, so status lands atomically
with the code, and there are no merge conflicts on shared docs
(_separate before serializing shared state_). When a branch is merged, the
lead updates the roadmap/TODO from the track file.

## The lifecycle of a task

1. **Brief.** The lead picks a TODO item or roadmap step and runs
   `just wt-new <slug>`, which creates the worktree and a
   `plans/<slug>.md` from the template inside it. The lead fills in the goal
   and the done condition there (it reaches `main` when the branch merges).
2. **Kick off.** Start Pi in the worktree with a short prompt:
   `Read AGENTS.md, then plans/<slug>.md. <one-line goal>.`
3. **Work.** The worker works in small commits, each passing `just check`, and
   keeps the checklist and Assumptions in its track file up to date.
4. **Prove it.** The worker verifies on the real artifact (see [Senses](#senses)).
   Anything only Ed can judge goes into the track file as a `just try …` command
   plus a checklist.
5. **Hand back.** The worker finishes with a short report: what changed, the
   evidence, the assumptions made, and what is waiting on Ed. If it has to stop
   early it uses the `handoff` skill.
6. **Review & merge.** The lead reads the diff (optionally running the
   `reviewer` subagent), Ed does any `just try`s, then the lead runs
   `just wt-merge <slug>` (rebases onto main and fast-forwards) and
   `just wt-rm <slug>`.

Fresh session per task. Resume an old session only when it holds state that's
expensive to move (uncommitted work, a running process); otherwise start fresh
from the track file (`pickup` skill).

### Track files

`plans/_template.md` is the template; `just wt-new` copies it into the new
worktree. The sections that matter most: **Done when** (checkable),
**Try it** (what Ed should do and judge), and **Assumptions** (what was decided
without asking him).

## Prototypes vs real code

A lot of the early phases are about decisions that depend on how things feel
(trackpad mappings, visual language). For those, use the `prototype` skill:
throwaway code under `crates/lab*` or `scratch/`, with variants behind a hotkey
switcher. The deliverable is a **decision recorded in the plan**, not the code.
The real implementation comes after, built properly.

## Senses

Agents can't hear, touch, or see oqo, so we build them senses. This is the
practical reason for the record/replay boundary in the roadmap:

- **Input:** touch and key events are our own types, logged to files and
  replayable without hardware. Tests drive the app from recorded logs.
- **Audio:** the engine can render offline. Input log → WAV → measurements
  (peak, RMS, NaN/denormal, spectrum, onset times). No bit-exact goldens;
  compare with tolerances.
- **Screen:** render a frame headless to PNG, or `screencapture` the window.
  Agents can read PNGs.
- **Real-time safety:** checked mechanically, not by review.

The `verify` skill is the living recipe for using these. Whenever you build a
new sense or a new way to check something, add it there.

What stays with Ed: feel, sound, latency perception, joy.

## Principles

The `principles` skill holds a short set of named rules (adapted from
pstack). Ed may steer with their names ("prove it works", "build the lever",
"exhaust the design space"); read the matching reference when he does.

## Growing the methodology

This doc is expected to change. When something goes wrong twice, prefer
encoding the fix (a `just` recipe, a lint, a test, an extension) over adding
prose. Keep `AGENTS.md` short; detail belongs here or in skills.

## Rust specifics

- Each worktree has its own `target/`, so the first build in a new worktree is
  slow. Sharing `CARGO_TARGET_DIR` would serialize parallel builds on a lock.
  If this hurts, add `sccache` (TODO).
- Workspace lints live in the root `Cargo.toml`; `just check` runs fmt,
  clippy with `-D warnings`, and tests.
