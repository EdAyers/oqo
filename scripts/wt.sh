#!/usr/bin/env bash
# Worktree helper for the lead/worker flow in docs/methodology.md.
set -euo pipefail

cmd=${1:?usage: wt.sh new|merge|rm <slug>}
slug=${2:?usage: wt.sh new|merge|rm <slug>}
root=$(git rev-parse --show-toplevel)
wt_dir="$(dirname "$root")/oqo-wt/$slug"

case "$cmd" in
new)
    git -C "$root" worktree add -b "$slug" "$wt_dir" main
    plan="$wt_dir/plans/$slug.md"
    if [[ ! -e "$plan" ]]; then
        sed -e "s/<slug>/$slug/g" -e "s/^> \*\*Status:\*\* .*/> **Status:** in progress. **Branch:** $slug/" \
            "$root/plans/_template.md" >"$plan"
    fi
    echo "worktree: $wt_dir"
    echo "track file: $plan (fill in Goal and Done when)"
    echo "start a worker: cd $wt_dir && pi \"Read AGENTS.md, then plans/$slug.md. <goal>\""
    ;;
merge)
    [[ "$(git -C "$root" branch --show-current)" == main ]] || { echo "run from main" >&2; exit 1; }
    [[ -z "$(git -C "$root" status --porcelain)" ]] || { echo "main has uncommitted changes" >&2; exit 1; }
    [[ -z "$(git -C "$wt_dir" status --porcelain)" ]] || { echo "$slug worktree has uncommitted changes" >&2; exit 1; }
    # Parallel branches that add crates always conflict on Cargo.lock: take the
    # branch's lock and let cargo re-add the other members. Stop on anything else.
    if ! git -C "$wt_dir" rebase main; then
        while [[ -n "$(git -C "$wt_dir" diff --name-only --diff-filter=U)" ]]; do
            if [[ "$(git -C "$wt_dir" diff --name-only --diff-filter=U)" != Cargo.lock ]]; then
                echo "rebase conflict beyond Cargo.lock; resolve in $wt_dir, then rerun" >&2
                exit 1
            fi
            git -C "$wt_dir" checkout --theirs Cargo.lock
            (cd "$wt_dir" && cargo metadata --format-version 1 >/dev/null)
            git -C "$wt_dir" add Cargo.lock
            GIT_EDITOR=true git -C "$wt_dir" rebase --continue || true
        done
    fi
    (cd "$wt_dir" && just check)
    git -C "$root" merge --ff-only "$slug"
    echo "merged $slug into main. Update plans/roadmap.md / TODO.md, then: just wt-rm $slug"
    ;;
rm)
    git -C "$root" worktree remove "$wt_dir"
    git -C "$root" branch -d "$slug"
    ;;
*)
    echo "unknown command: $cmd" >&2
    exit 1
    ;;
esac
