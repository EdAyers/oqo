# oqo task runner. `just` lists recipes.

export PATH := env_var('HOME') + "/.cargo/bin:" + env_var('PATH')

default:
    @just --list

# The gate: run before every commit. Quiet on success; full output of the failing step on failure.
check:
    @scripts/check.sh

# The gate with all cargo output.
check-verbose:
    @CHECK_VERBOSE=1 scripts/check.sh

fmt:
    cargo fmt --all

fmt-check:
    cargo fmt --all -- --check

clippy:
    cargo clippy --workspace --all-targets -- -D warnings

test:
    cargo test --workspace

# Create a worktree at ../oqo-wt/<slug> on a new branch, with plans/<slug>.md from the template.
wt-new slug:
    scripts/wt.sh new {{slug}}

# Rebase <slug> onto main and fast-forward main to it (lead only, run from ~/oqo on main).
wt-merge slug:
    scripts/wt.sh merge {{slug}}

# Remove the worktree and delete its (merged) branch.
wt-rm slug:
    scripts/wt.sh rm {{slug}}

# List worktrees.
wt-ls:
    git worktree list

# Live latency gate (~10 s, silent): the real app with synthetic input; fails if key -> samples p50 > 4 ms, exits 3 if there is no screen/audio device. `just verify-live 8`, LIMIT_MS=5.
verify-live secs="6":
    @scripts/verify-live.sh {{secs}}

# Run oqo (windowed; `--module <id>` picks a registered module (`just run modules` lists them); Esc grabs/releases the trackpad, cmd-q quits). `just run --fullscreen`, `--secs 20`, `--vol 0.1`.
run *args:
    cargo run --release -p oqo -- {{args}}

# Replay an input log headless: `just replay scratch/oqo-123.jsonl --wav out.wav --png-dir scratch/frames`.
replay log *args:
    cargo run --release -p oqo -- replay {{log}} {{args}}

# Scaffold crates/oqo-mod-<name> from the template and register it: `just new-module pluck` (instrument), `just new-module echo --kind sequencer`, `just new-module wobl --kind modulator`, `just new-module fizz --kind effect --slot colour` (the slot is required: colour, space or glue).
new-module name *args:
    scripts/new-module.sh {{name}} {{args}}

# Run the module harness for one registered module and print the report (numbers, PNG + WAV paths). `just module --all` runs every module.
module name:
    cargo run --release -p oqo-harness -- {{name}}

# Launch a prototype: `just try <name> [args]` runs crate `lab-<name>` (release). No per-lab recipes needed.
try name *args:
    cargo run --release -p lab-{{name}} -- {{args}}

# What each palm-rejection mode does to recorded sessions: `just palm scratch/oqo-*.jsonl` (see docs/palm-rejection.md).
palm *logs:
    cargo run --release -p oqo -- palm {{logs}}
