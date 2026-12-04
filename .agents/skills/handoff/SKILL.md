---
name: handoff
description: Pause in-flight work cleanly so a fresh session can resume it. Use when Ed says to pause/stop for now, when context is getting full, or when you must stop before the task is done. Not for "keep going".
---

# Handoff

You own a clean stop. Leave a checkpoint a cold-start agent can resume from.
Adapted from pstack's pause-safely playbook.

1. **Stop at a safe boundary.** Finish the current small step or back it out.
   Start nothing new.
2. **Nothing irreversible.** No merging to `main`, no deleting branches or
   worktrees.
3. **Make the work durable.** Commit uncommitted edits on your branch as one
   `wip: <what>` commit. If `just check` fails, still commit, and say so in one
   line in the commit body.
4. **Write the resume note** in the "Resume" section of your `plans/<track>.md`
   (and commit it): intent, what's done and verified, current state, the
   exact next step, key files, gotchas, and anything you were holding in your
   head that isn't on disk. Update the Status line.

**Report:** where you stopped, the commits made, whether `just check` passes,
and the first action on resume. This is a pause, not a final report.
