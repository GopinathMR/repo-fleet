---
name: rfleet
description: Use before editing files in, or opening or merging a PR for, a git repo that sits inside an rfleet workspace (a parent folder has .rfleet/workspace.toml listing the repo), and whenever an rfleet command is run. Makes symlinked repos editable with `rfleet workspace edit --worktree-name`, and returns merged repos to symlinks. Ignore this skill for any repo without a parent .rfleet/workspace.toml that lists it.
---

# rfleet

rfleet builds a workspace per task: a folder with `.rfleet/workspace.toml`, holding one
subfolder per repo. Each repo is either:

- a **symlink** to the shared mirror clone. It is read-only context. Every workspace sees the
  same clone, so an edit there changes it for all of them, on no feature branch.
- a **worktree** on its own branch. This is where changes go.

The full CLI is in [references/cli-reference.md](references/cli-reference.md).

## 1. Is this repo managed?

Do this first, every time. A repo is managed only if a parent folder of it has
`.rfleet/workspace.toml` and that file's `[[repo]]` entries list it.

From the folder of the file you're about to change:

```sh
(cd "<dir of the file>" && rfleet workspace ls)
```

- `no .rfleet/workspace.toml found in … or any parent` (exit 1) → not managed.
- The output lists `<name>  <type>` rows. The repo is the folder directly under the workspace
  folder that contains your file. Not in the list → not managed.
- A file directly in the workspace folder, or in the repo listed as `root`, is the workspace's
  own repo: it is already editable.

**Not managed → stop here. Nothing else in this skill applies; edit, commit and open PRs as
usual.**

## 2. Check rfleet

Run `rfleet --version`.

- Command not found → tell the user to install it (`brew install GopinathMR/tap/rfleet`) and
  run no rfleet commands.
- Older than 0.2.0 → tell the user to run `brew upgrade rfleet`; `--worktree-name` and
  `mirror --repo` need 0.2.0.

## 3. Before editing a managed repo

Look at the repo's type in `rfleet workspace ls`:

- `worktree` or `root` → edit.
- `symlink` → make it editable first, then edit:

  ```sh
  rfleet workspace edit <repo> --worktree-name <name>
  ```

  It prints `<repo>: worktree on branch <name>`. Edit only after that succeeds.

Never edit a symlinked repo's files, by any path or tool, before running `edit`. A hook blocks
Edit and Write there; shell edits (`sed -i`, `>`) aren't caught, so don't use them to get around
it.

### Choosing `<name>`

The name is the branch the work lands on, so make it say what the change is:

- `<type>/<short-kebab-intent>`, with `<type>` one of `feat`, `fix`, `docs`, `chore`,
  `refactor`. For example `fix/login-timeout`, `feat/export-csv`.
- About 40 characters at most, a valid git branch name, never the repo's default branch.
- When one change spans several repos, use the same name in each.
- If you can't tell the intent or scope of the change for this repo from the conversation, use
  the workspace name (`name` under `[workspace]` in `.rfleet/workspace.toml`).

### When `edit` fails

Show the user rfleet's message and don't edit the file. Common cases:

- `branch <name> already exists …` → pick another name, or ask the user whether the existing
  branch is theirs.
- `<repo> has kept branch <branch> …` → a forced reset kept unfinished work. Run
  `rfleet workspace edit <repo>` without `--worktree-name` to resume it, unless the user says
  otherwise.
- `invalid worktree name …` → choose a valid branch name.

## 4. After opening a PR from a managed repo

Only for a repo that is managed (step 1) and a `worktree`. Run commands from the workspace
folder.

Right after `gh pr create` succeeds, check the repo:

```sh
rfleet workspace status-repo <repo>
```

- `local-dirty` → tell the user there is uncommitted work left in `<repo>`, so you won't watch
  the PR. Stop.
- Anything else → watch the PR. Start this with the Bash tool's `run_in_background` so the
  conversation isn't blocked; you're notified when it exits:

  ```sh
  until s=$(gh pr view <pr-url> --json state -q .state) && [ "$s" != OPEN ]; do sleep 60; done; echo "$s"
  ```

  It prints `MERGED` or `CLOSED`. One watch per PR. The watch ends with the session; nothing
  carries over.

When the watch prints:

- `MERGED` → run the cleanup below.
- `CLOSED` → tell the user the PR was closed without merging, and leave `<repo>` as a worktree.

When the user asks you to merge a PR for a managed repo, run the cleanup right after
`gh pr merge` succeeds. Don't merge PRs unless asked.

### Resetting while the PR is open

When the user wants the repo back to a symlink before the PR merges (don't do this on your own;
the watch above is the default):

```sh
rfleet workspace reset-repo <repo> --skip-remote-delete
```

It deletes the local branch, keeps `origin/<branch>` for the PR, and accepts
`unmerged-change-on-remote` without `--force` (dirty or unpushed work is still refused). Relay
the `info:` / `warning:` line it prints: it says whether GitHub will delete the branch on merge
or the user must. To pick the branch up again for review changes:
`rfleet workspace edit <repo> --worktree-name <branch> --resume-remote-branch`.

### Cleanup after a merge

```sh
base=$(gh pr view <pr-url> --json baseRefName -q .baseRefName)   # usually main
rfleet mirror --repo=<repo> git pull origin "$base"
rfleet workspace reset-repo <repo>
```

1. The pull brings the shared mirror clone up to date, so the symlink will show the merged code.
   If it fails, show the error and stop; don't run `reset-repo`.
2. `reset-repo` prints `<repo>: back to symlink (merged branch <name> deleted)`. Tell the user
   `<repo>` is a read-only symlink again.
3. If `reset-repo` refuses (`<repo> is local-dirty; pass --force …`, or unmerged commits), show
   rfleet's message and leave `<repo>` as a worktree. Never add `--force` unless the user asks:
   it throws away their work.
