# vendor/

Third-party crates copied in as published (no network at build time). Convention:

- They live here, **not** under `crates/`: the root `Cargo.toml` has `exclude = ["vendor"]`, so
  they are not workspace members. `cargo fmt --all`, `clippy -D warnings`, `cargo test --workspace`
  and doctests never touch them, and nothing needs `#![allow(warnings)]` hacks in the source.
- Our crates depend on them by path: `foo = { path = "../../vendor/foo" }`. They are built (and
  nothing else) when a member needs them.
- Each has its own `Cargo.toml` `[lints]` (`warnings = "allow"`), a `LICENSE`, and a `VENDORED.md`
  with the source URL + commit and every local change, kept minimal so an update is a diff.
- Edit vendored source only when you must, and record it in `VENDORED.md`.
