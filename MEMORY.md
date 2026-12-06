# repo-fleet memory

Repo-specific facts. One per line, terse. Spec + design: `specs/fleet/cli/01.initial-repo-setup-{spec,design}.md`.

## Layout
- `crates/rfleet` = library (all behavior), `crates/rfleet-cli` = bin `rfleet` (parse, print, exit codes).
- Handles: `Mirror` (dir, abs workspace base dir, manifest) and `Workspace` (owns its `Mirror`).
  Resolve once, then call methods. Never add a function that takes `cwd` and re-walks.
- Workspace base dir defaults to `../dev-sandbox/workspaces` (sibling of mirror; mirror = clones + `.rfleet/` only). `Mirror::open` resolves `..` lexically so printed paths have no `..`. Old manifests keep their value.
- `RepoState` is computed once (one `git fetch`) and passed into `remove_repo`/`reset_repo`/`reset`/`remove`;
  those re-check the guard against it. Keep it that way so `--dry-run`, the `--force` warning and the guard agree.
- Only `git.rs` spawns processes. Status rules are a pure fn (`status::classify`), unit-tested in a table;
  same for mirror clones (`mirror_status::classify_mirror`). `git::each` backs both `mirror git` and
  `workspace git`.
- `rfleet mirror --repo=X git …`: `--repo` lives on `MirrorArgs` (mirror level, per user), filters `Mirror::git(only, …)`; any other mirror subcommand with `--repo` → clap usage error (exit 2) in `mirror::run`.
- Env read only in CLI (`main.rs::mirror()` → `Mirror::discover(cwd, fallback)`): library never calls `env::var` (process-global, racy in parallel tests). `RFLEET_MIRROR_DIR` is fallback after the walk. `workspace --workspace=N` = `mirror()?.workspace(N)`; init + flag → exit 2. Hooks still path-only.
- e2e: test env vars with `.env(...)` on the child `Command` (`rfleet_env` helper), never `set_var`.
- `--json` (fleet/cli 05, 0.3.0): JSON lives only in the CLI, built with `serde_json::json!` next to each text branch; library has no JSON. `emit` = one line on stdout; failure = `{"error"}` on stderr, stdout empty. Guard refusals (`Unmerged`/`Unremovable`) are wrapped as `workspace::Blocked` so `main` adds `repos` (losses). Partial results (reset skipped, `mirror ls -l` fetch-failed, git failure) print JSON and exit 1. Parse errors: `try_parse` + argv has `--json` → JSON, exit 2.
- `rfleet print …` (fleet/cli 06, 0.3.1): `print.rs`, one value per command; JSON key = kebab subcommand name (`{"mirror-path": …}`, user's call, unlike snake_case elsewhere). `main::workspace(Option<name>)` is the one resolver for `--workspace`/cwd, shared with `workspace::run`.
- Workspace display name (0.3.2): optional `display_name` in `[workspace]`; `Workspace::display_name()` falls back to `name`. CLI trims + rejects empty (`usage_error`, exit 2); clap enforces name xor `--clear`. JSON key `workspace-display-name` (user's call). Pre-0.3.2 rfleet drops the key on its next save (serde ignores unknown fields, then rewrites).
- `mirror workspaces --json` entries carry `display_name` (0.3.3, fallback applied) for Sol.app's workspace bar; text output unchanged.
- zsh completion renders flags with no short form as `'()--flag[help]'`, so match `--flag[help` in tests, not `'--flag[`.
- `git::each(dirs, args, capture, before)` returns `GitReport` with `runs`; capture uses `output()` with stdin null (prompts fail, never hang).
- `Mirror::workspaces()` = subdirs of base dir with `.rfleet/workspace.toml`, sorted; missing base dir → empty; bad toml → error (lib can't warn).
- Root worktree (template repo) = first `[[repo]]` entry with `type = "root"`; `repo_path` maps it to the
  workspace dir. Loops pick it up for free; guards (`add_repo`, `edit`, `remove_repo`, `reset_repo`)
  return `Error::RootRepo`. `remove` partitions root out and removes it last.
- Branch rule: worktree creation refuses an existing `{ws}` branch (local or origin) unless the entry has
  `kept_branch` (set only by a forced reset). `delete_branch` is the one place branches get deleted.
- Worktree branch = `[[repo]] worktree_name` (written on every worktree/root entry; absent in old files → workspace name). Always resolve via `Workspace::worktree_name(repo)` / `RepoState.branch`, never `ws.name()`. Merged reset drops it; forced reset keeps it with `kept_branch`, and `edit` refuses a different name over a kept branch (`Error::KeptBranch`) so kept work is never orphaned. `check_branch` (default-branch + `git check-ref-format --branch`) guards create and delete.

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
- `owner/name` shorthand expands to `git@github.com:owner/name.git` (SSH, not https). Full URLs and scanned origins used verbatim; existing clone keeps its origin.
- Test git calls pass `-c user.name … -c commit.gpgsign=false`, so the user's git config can't break them.
- `crates/rfleet-cli/tests/e2e.rs` drives the real binary; set `PWD` alongside `current_dir`. The `rfleet()` helper must `env_remove("RFLEET_MIRROR_DIR")`: a workspace's direnv exports it and broke the "not set" tests.
- `git rev-parse --abbrev-ref X` echoes `X` on stdout even when it fails; use `show-ref --verify` in tests that check captured stdout.
- `cli::tests::cli_reference_doc_matches_help` fails if `docs/cli-reference.md` lacks a ``### `rfleet …` ``
  heading per leaf command or any clap help string verbatim. Document new commands in the same slice.
- Gate: `cargo fmt --all -- --check && cargo clippy --all-targets --all-features -- -D warnings && cargo test --all`.

## Claude Code plugin (fleet/cli 03)
- Marketplace `.claude-plugin/marketplace.json` (name `repo-fleet`) → plugin `plugins/rfleet/`
  (skill `skills/rfleet/SKILL.md`, `references/cli-reference.md`, `hooks/hooks.json`).
- `references/cli-reference.md` is a copy of `docs/cli-reference.md`; after editing docs run
  `cp docs/cli-reference.md plugins/rfleet/skills/rfleet/references/cli-reference.md`
  (test `plugin_reference_matches_docs`). `plugin.json` version must equal the crate version.
- `rfleet hook session-start` injects `additionalContext` (workspace + repo types) so Claude loads the skill before the first edit; without it, Claude only found the skill after the PreToolUse deny (seen in a live test).
- `rfleet hook pre-tool-use` (`crates/rfleet-cli/src/hook.rs`) uses `Workspace::discover(file)`
  + `symlink_repo_for`; mirror clone paths aren't managed → allowed. `discover` resolves `..`.

- Default worktree branch is one helper, `Workspace::default_branch`, shared by `edit`, `add-repo --edit`, `apply-template --edit`: display name slugged (lowercase ASCII alnum, other runs → `-`), else workspace name when unset/empty/fails `check_branch`. `edit` checks a kept `worktree_name` first. Root repo stays on `{workspace}`.
- (0.3.5) `workspace init --ws-template=<repo>`: `Mirror::init_workspace_from` → shared `init_with(name, Option<MirrorRepo>)`; repo checked first via `cloned_repo` (also used by `set_workspace_template`); manifest never written. `mirror get-ws-template` → `{"ws-template": name|null}`, unset = empty stdout + stderr note, exit 0.
- (0.3.6) `~`/`$VAR`/`${VAR}` expand (shellexpand) in `manifest_dir`, `workspace_base_dir`, `$RFLEET_MIRROR_DIR` — at use sites only (`config::expand`, `Mirror::open_from`); structs keep raw text so `save` round-trips. Unset → `Error::UnsetVar` naming origin. Tests needing a custom `$HOME`/env go in e2e (child env), not lib tests: in-process `set_var` races.
- (fleet/cli 10) `--skip-remote-delete` on reset-repo/reset/rm-repo/rm = `teardown::Remote::Keep`, threaded
  next to `Force` (independent: `--force --skip-remote-delete` is valid). Guards use
  `Status::{resettable_with, removable_with}(remote)`: Keep also admits `UnmergedChangeOnRemote`.
  `delete_branch(name, remote)` skips `push --delete` for Keep. Keep reset → `Reset::RemoteBranchKept`,
  NOT `kept_branch` (user's call); resume = `edit --resume-remote-branch` (`workspace::Resume`), which
  lets `add_worktree` base on `origin/{branch}` when only origin has it.
- `pr.rs`: note for a kept remote branch. Pure `note_for(branch, PrFacts)` (unit table) +
  `Mirror::remote_branch_note(repo, branch, gh: &Path)` (on Mirror because `rm` consumes the Workspace).
  `gh` spawns via `git::tool` (git.rs stays the only spawner); gh failure → warning, never an Error.
  Tests pass a fake `gh` script path (lib) or prepend its dir to the child's PATH (e2e).
