# repo-fleet memory

Repo-specific facts. One per line, terse. Spec + design: `specs/fleet/cli/01.initial-repo-setup-{spec,design}.md`.

## Layout
- `crates/rfleet` = library (all behavior), `crates/rfleet-cli` = bin `rfleet` (parse, print, exit codes).
- Handles: `Mirror` (dir, abs workspace base dir, manifest) and `Workspace` (owns its `Mirror`).
  Resolve once, then call methods. Never add a function that takes `cwd` and re-walks.
- `RepoState` is computed once (one `git fetch`) and passed into `remove_repo`/`reset_repo`/`reset`/`remove`;
  those re-check the guard against it. Keep it that way so `--dry-run`, the `--force` warning and the guard agree.
- Only `git.rs` spawns processes. Status rules are a pure fn (`status::classify`), unit-tested in a table.

## Traps
- clap optional-value flag: `--verbose` needs `require_equals = true`, or `rfleet --verbose template ls`
  eats `template` as the flag's value.
- Worktree branches are created with `git worktree add --no-track -b {ws} … origin/{default}`. Without
  `--no-track` the branch tracks `origin/main` and a plain `git push` fails (upstream name differs).
- A workspace named like a repo's default branch is refused for worktrees (`branch_for`): teardown runs
  `branch -D {ws}` and `push --delete {ws}`, which would otherwise hit `main`.
- `workspace rm` removes `.rfleet/` then `fs::remove_dir` (never `remove_dir_all`) so user files survive.
- CLI `cwd()` prefers `$PWD` over `current_dir()` (macOS resolves symlinks in getcwd).

## Tests
- No network: `tests/common` builds bare repos under a tempdir and uses `file://` URLs as origin;
  `Mirror::add_repo` accepts URLs as well as `owner/name` for this reason.
- Test git calls pass `-c user.name … -c commit.gpgsign=false`, so the user's git config can't break them.
- `crates/rfleet-cli/tests/e2e.rs` drives the real binary; set `PWD` alongside `current_dir`.
- Gate: `cargo fmt --all -- --check && cargo clippy --all-targets --all-features -- -D warnings && cargo test --all`.
