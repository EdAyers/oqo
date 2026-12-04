---
name: pickup
description: Resume work a previous session started on a track, from its plans/<track>.md and branch. Use when told to pick up, continue or take over a track or branch.
---

# Pickup

You own the resume point. Read the prior trail; don't redo it. Adapted from
pstack's session-pickup playbook.

1. **Read the trail.** `plans/<track>.md` (especially Status, Assumptions,
   Resume), then `git log main..HEAD` and `git status`. The trail is
   authoritative input; don't re-derive decisions it records.
2. **Reconstruct state.** What landed, what's in progress, what's waiting on Ed
   (Try it / Decisions sections).
3. **Diff done vs pending** against "Done when". Name the resume point. Don't
   redo completed work or re-run the prior investigation.
4. **Check inherited claims** that matter for the next step on the real
   artifact (`just check`, the relevant `verify` sense). A prior self-report
   is not proof.
5. **Clear the Resume section** once you've taken over, and carry on with the
   task.

**Report** (briefly, then continue): where the previous session stopped, what
you inherited vs re-checked, and the resume point.
