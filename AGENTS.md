oqo: an OP-1-inspired instrument for the MacBook (keyboard + trackpad, no pointer UI). Rust, native macOS, local-only repo.

# Read first

- `plans/roadmap.md`: design sketch, decisions, phases. Check its status line to see where we are.
- `docs/methodology.md`: how agents work here (lead vs workers, worktrees, plans, verification). Read it before starting any task bigger than a one-file fix.
- `docs/inspiration/op-1.md`: Ed's OP-1 post, the "why" behind the design. Read when making product/UX calls.

# Layout

- `crates/`: Cargo workspace members.
- `vendor/`: third-party crates copied in as published (not workspace members: no fmt/clippy/doctests; see `vendor/README.md`). Never vendor under `crates/`.
- `plans/`: working docs per track. `roadmap.md` is edited only by the lead session; workers edit their own `plans/<track>.md`.
- `docs/`: evergreen docs (methodology, architecture, module contract once it exists).
- `docs/inspiration/`: Ed's own writing. Read-only for agents (enforced by `.pi/extensions/protected-paths.ts`).
- `TODO.md`: issue tracker. Tick items off when done.
- `scratch/`: throwaway files and prototypes. Not checked in.
- `.agents/skills/`: project skills (`principles`, `prototype`, `verify`, `handoff`, `pickup`, `module`).
- `.pi/`: Pi extensions (`notify`, `protected-paths`, `subagent`) and subagent definitions (`.pi/agents/`).

# Rules

- **`just check` is the gate.** It must pass before every commit. Run `just` to list the other recipes. If cargo is not on PATH: `export PATH="$HOME/.cargo/bin:$PATH"`.
- **Record/replay boundary.** Every input/output (touch, keys, audio, screen) is converted to our own types at the edge and must be recordable and replayable headless. Never let raw platform types leak past the edge. This is how you verify your work; see the `verify` skill.
- **Real-time audio thread:** no allocation, locks, logging, or syscalls. Will be enforced mechanically (rtsan / assert_no_alloc) once the engine exists.
- **Don't block on Ed for reversible work.** Pick the recommended option, record it under "Assumptions" in your plan file, and carry on. Stop and ask only for irreversible actions or product/taste calls that no prototype can settle.
- **Ed is the only judge of feel, sound and joy.** For those, hand him a `just try …` command and a short checklist, not a diff.
- **Encode lessons in structure.** If Ed corrects the same thing twice, add a lint, test, or script rather than more prose here.
- Workers never commit to `main` and never edit `plans/roadmap.md` or `TODO.md`; the lead merges.

# Commits

Angular style: `feat(lab): trackpad strip mapping`, `fix(engine): …`, `docs(methodology): …`, `chore: …`. Body says what changed and why. Small, single-purpose commits, each passing `just check`.
