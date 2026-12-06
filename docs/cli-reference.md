# rfleet CLI reference

Every command, argument and option `rfleet` accepts. The one-line summaries and the
descriptions in the argument tables are the same help strings that `rfleet --help` and
`rfleet completion zsh` show. A unit test in `crates/rfleet-cli/src/cli.rs` fails if this file
falls out of sync with them.

```
rfleet [--verbose[=true|false]] [--json] <command> <subcommand> [args]
```

- [Concepts](#concepts)
- [Global options](#global-options)
- [Output and exit codes](#output-and-exit-codes)
- [mirror](#mirror): [init](#rfleet-mirror-init), [add-repo](#rfleet-mirror-add-repo), [ls](#rfleet-mirror-ls), [git](#rfleet-mirror-git),
  [workspaces](#rfleet-mirror-workspaces), [set-ws-template](#rfleet-mirror-set-ws-template),
  [get-ws-template](#rfleet-mirror-get-ws-template)
- [template](#template): [init](#rfleet-template-init), [add-repo](#rfleet-template-add-repo),
  [ls](#rfleet-template-ls), [describe](#rfleet-template-describe)
- [workspace](#workspace): [init](#rfleet-workspace-init), [add-repo](#rfleet-workspace-add-repo),
  [edit](#rfleet-workspace-edit), [apply-template](#rfleet-workspace-apply-template),
  [status-repo](#rfleet-workspace-status-repo), [ls](#rfleet-workspace-ls),
  [rm-repo](#rfleet-workspace-rm-repo), [reset-repo](#rfleet-workspace-reset-repo),
  [reset](#rfleet-workspace-reset), [rm](#rfleet-workspace-rm), [git](#rfleet-workspace-git),
  [set-display-name](#rfleet-workspace-set-display-name), [get-display-name](#rfleet-workspace-get-display-name)
- [print](#print): [mirror-path](#rfleet-print-mirror-path),
  [workspace-base-path](#rfleet-print-workspace-base-path),
  [workspace-name](#rfleet-print-workspace-name), [workspace-path](#rfleet-print-workspace-path)
- [completion](#completion): [zsh](#rfleet-completion-zsh)
- [hook](#hook): [pre-tool-use](#rfleet-hook-pre-tool-use), [session-start](#rfleet-hook-session-start)
- [Files](#files)

## Concepts

| Term | Meaning |
|------|---------|
| mirror | A directory holding one clone of every repo, each on its default branch, plus `.rfleet/manifest.toml`. |
| workspace base dir | The directory holding all workspaces: `workspace_base_dir` in the manifest, relative to the mirror or absolute ([`~` and `$VAR` expand](#paths)). Default `../dev-sandbox/workspaces`, a sibling of the mirror, so the mirror holds only clones and `.rfleet/`. |
| workspace | `{workspace base dir}/{name}`, with `.rfleet/workspace.toml`. One per feature or task. |
| symlink repo | A workspace entry that links to the mirror clone. Read-only context, nothing copied. |
| worktree repo | A workspace entry that is a `git worktree` of the mirror clone, on a branch named after the workspace. |
| worktree name | The branch of a worktree repo, written `{branch}` below: `worktree_name` on its `[[repo]]` entry in `workspace.toml`. Defaults to the display name converted to a branch name (`Sol → rfleet` → `sol-rfleet`), else the workspace name; `--worktree-name` on `workspace edit` or `workspace add-repo --edit` picks another. |
| template | A named list of mirror repos, at `.rfleet/templates/{name}.toml`, to add to a workspace in one step. |
| workspace template repo | The one mirror repo (set with `mirror set-ws-template`) that new workspaces are created from. Use it for shared files at the workspace root, such as `CLAUDE.md`, `MEMORY.md` or agent hooks. |
| root repo | In a workspace made from the template repo, the workspace directory itself: a worktree of that repo on branch `{workspace}`, listed with type `root`. |

**Where commands run.** Every `mirror` command except `init`, every `template` command, and `workspace init`
look for the mirror in the current directory or any parent. From inside a workspace they
follow the workspace back to its mirror. All other `workspace` commands look for the workspace
in the current directory or any parent, so they work from inside any of its repos, symlinked
ones included. `rfleet` reads the shell's `$PWD` for this, because macOS resolves symlinks in
the physical working directory.

**From anywhere else.** When the current directory is in neither a mirror nor a workspace,
commands that need the mirror use `$RFLEET_MIRROR_DIR`: the mirror's root directory (the one
holding `.rfleet/manifest.toml`), absolute or relative to the current directory. An empty value
counts as unset. The walk up from the current directory always comes first, so the variable never
overrides the mirror you're in. To pick a workspace from outside it, pass
[`--workspace <NAME>`](#workspace): it opens `{workspace_base_dir}/{NAME}` of the mirror found
that way, and wins over the workspace the current directory is in.

```sh
export RFLEET_MIRROR_DIR=~/src/mirror
rfleet mirror ls
rfleet workspace --workspace=checkout-v2 edit api
```

<a id="paths"></a>**Paths.** `manifest_dir` in `workspace.toml`, `workspace_base_dir` in
`manifest.toml` and `$RFLEET_MIRROR_DIR` expand `~`, `~/…`, `$VAR` and `${VAR}` when rfleet reads
them, so `manifest_dir = "~/src/mirror"` works on any machine whose mirror is in the same place.
Commands that rewrite those files keep the text as written. An unset variable is an error:
`$VAR is not set (in {file or $RFLEET_MIRROR_DIR})`, exit `1`. A set but empty variable expands to
an empty string. `workspace init` still writes an absolute `manifest_dir`.

**Names.** Repo, template and workspace names must be plain names: not empty, not `.` or `..`,
and without `/` or `\`.

## Global options

| Option | Description |
|--------|-------------|
| `--verbose[=<VERBOSE>]` | Print each git command to stderr before running it |
| `--json` | Print the result as JSON on stdout, and errors as JSON on stderr |

Accepted anywhere on the command line. Write it bare (`--verbose`) or with `=`
(`--verbose=true`, `--verbose=false`). A space-separated value isn't accepted, so
`rfleet --verbose template ls` works as expected. Each git command is echoed as `+ git -C {dir} …`.

`-h, --help` prints help for any command, and `-V, --version` prints the version.

## Output and exit codes

Data goes to **stdout**: paths, names, statuses, tables. Progress and errors go to **stderr**,
and errors are prefixed `rfleet:`. Scripts and agents can read stdout without filtering.

| Code | Meaning |
|------|---------|
| `0` | Success |
| `1` | Error or refusal: not in a mirror or workspace, unknown name, a guard refused without `--force`, a git command failed, `rm-repo --dry-run` on a repo that isn't removable, `reset` skipped a repo, or `workspace git` failed in a repo |
| `2` | Usage error: unknown command or option, missing argument |

### JSON output

With `--json` (accepted anywhere on the command line), stdout is exactly one line of JSON: the
command's result. Progress and notices still go to stderr as text, and exit codes don't change.
A command that fails prints nothing on stdout and one JSON object on stderr:
`{"error": "<message>"}`, the same message text mode prints after `rfleet: `. A usage error
with `--json` uses the same shape and exits `2`. Statuses are the same kebab-case words text
mode prints, and paths are absolute.

| Command | stdout with `--json` |
|---------|----------------------|
| `mirror ls` | `[{"name"}]`; with `-l`: `[{"name", "origin", "status", "error"?}]` (`error` only on `fetch-failed`) |
| `mirror workspaces` | `[{"name", "dir", "display_name"}]` (`display_name` is the workspace name when none is set) |
| `template ls` | `[{"name"}]` |
| `template describe` | `{"name", "repos": [name]}` |
| `workspace ls` | `[{"name", "type"}]`; with `-l` each entry adds `"status"` |
| `workspace status-repo` | `{"repo", "status"}` |
| `mirror init` | `{"manifest", "created", "added": [name], "skipped": [dir]}` |
| `mirror add-repo` | `{"repo", "result": "cloned" \| "refreshed"}` |
| `mirror set-ws-template` | `{"repo"}` |
| `mirror get-ws-template` | `{"ws-template": "<repo>" \| null}` |
| `template init` | `{"name", "created"}` |
| `template add-repo` | `{"template", "repo"}` |
| `workspace init` | `{"name", "dir", "created"}` |
| `workspace add-repo`, `workspace edit` | `{"repo", "result": "linked" \| "worktree" \| "already-present", "branch"?}` (`branch` only for `worktree`) |
| `workspace apply-template` | `[ same as add-repo ]` |
| `workspace rm-repo` | `{"repo", "removed": true, "kept_branch"?, "notes"?}`; with `--dry-run`: `{"repo", "status", "removable"}` |
| `workspace reset-repo` | `{"repo", "result": "branch-deleted" \| "branch-kept" \| "remote-branch-kept" \| "unchanged", "branch", "notes"?}` |
| `workspace reset` | `{"reset": [ same as reset-repo ], "skipped": [blocked]}`; exit `1` when `skipped` isn't empty |
| `workspace rm` | `{"removed": true, "leftover_dir"?, "kept_branches": [repo], "notes"?}` |
| `mirror git`, `workspace git` | `[{"repo", "exit_code", "stdout", "stderr"}]`, one per repo git ran in |
| `workspace set-display-name`, `workspace get-display-name` | `{"workspace-display-name": "<display name, or the workspace name>"}` |
| `print <subcommand>` | `{"<subcommand>": value}`, e.g. `{"mirror-path": "/abs/dir"}`. The key is the kebab-case subcommand name. |

`mirror git` and `workspace git` with `--json` capture each repo's output instead of streaming
it, print no `== repo ==` banners, and close git's stdin, so a git command that prompts fails
instead of waiting. `exit_code` is `null` if git was killed by a signal. If git failed in any
repo, the full array is still printed and the exit code is `1`. `completion` and `hook` have
fixed output formats and refuse `--json` with an error (exit `1`).

`blocked` is `{"name", "status", "uncommitted": [line], "unmerged": [line]}`: the
`git status --porcelain` and unmerged `git log --oneline` lines that a `--force` would lose.
`notes` appears only with `--skip-remote-delete` and only when there is something to say:
`[{"repo", "level": "info" | "warning", "message", "pr": n | null}]`, the same lines stderr shows
(see [Keeping the branch on origin](#keeping-the-branch-on-origin)). With `reset`, each item of
`reset` carries its own.

When `rm-repo`, `reset-repo` or `rm` refuse without `--force`, the error object adds
`"repos": [blocked]`. A partial result, such as `reset` skipping a repo or `mirror ls -l` with a
failed fetch, still prints its JSON on stdout and exits `1`.

## mirror

Manage the mirror: the directory holding one clone of every repo

| Option | Description |
|--------|-------------|
| `--repo <REPO>` | Run `mirror git` in this repo only, not every repo |

`--repo` goes before the subcommand (`rfleet mirror --repo=api git pull`) and only applies to
[`mirror git`](#rfleet-mirror-git). With any other subcommand it is a usage error (exit `2`).

### `rfleet mirror init`

Create .rfleet/manifest.toml (no-op if it exists)

```
rfleet mirror init [DESTINATION_DIR] [--scan-dir <SCAN_DIR>]
```

| Argument / option | Description |
|-------------------|-------------|
| `[DESTINATION_DIR]` | Mirror directory [default: current directory] |
| `--scan-dir <SCAN_DIR>` | Add every git repo or worktree found directly under this directory |

- Creates the directory if needed. A new manifest gets `workspace_base_dir = "../dev-sandbox/workspaces"`.
  An existing manifest is never overwritten.
- `--scan-dir` looks one level deep. Each child with a `.git` directory or file is read with
  `git remote get-url origin` and added as with `mirror add-repo`. Several worktrees of one
  repo are added once. A repo without an `origin` remote is skipped and reported.
- stderr: `created {path}` or `already exists: {path}`, then `added {repo}` and
  `skipped {dir} (no origin remote)` lines for a scan.

### `rfleet mirror add-repo`

Clone a repo into the mirror, or refresh it if already cloned

```
rfleet mirror add-repo <REPO>
```

| Argument / option | Description |
|-------------------|-------------|
| `<REPO>` | owner/name on GitHub, or a git URL |

- `owner/name` becomes `git@github.com:owner/name.git` (SSH). Anything with a `:`, or starting
  with `/` or `.`, is used as a git URL or path as given, so `git@github.com:org/name.git`
  clones over SSH and an `https://` URL clones over HTTPS. The repo name is the URL's last
  segment without `.git`.
- If the repo is already in the mirror, its existing `origin` URL is kept.
- If `{mirror}/{name}` doesn't exist, the repo is cloned there. A failed clone leaves nothing
  behind.
- If it exists, the default branch is checked out and pulled from `origin`.
- The default branch is read from `origin/HEAD`, which is set from the remote if missing. The
  manifest entry (name, default branch, remote URL) is added or updated.
- stderr: `cloned {repo}` or `refreshed {repo}`.

### `rfleet mirror ls`

List repos in the mirror

```
rfleet mirror ls [-l]
```

| Argument / option | Description |
|-------------------|-------------|
| `-l` | Also show each repo's origin and its status against it |

- Without `-l`, stdout has one repo name per line, in manifest order. No git command runs.
- With `-l`, each repo is fetched (`git fetch --prune origin`), and each line is
  `{repo}  {origin}  {status}` in aligned columns. `{origin}` is `owner/name` for a GitHub
  URL and the full URL otherwise.
- The status compares the clone's `HEAD` with `origin/{default branch}`. The first rule that
  matches wins:

  | Status | When |
  |--------|------|
  | `local-dirty` | The clone has uncommitted changes or untracked files |
  | `ahead-of-origin` | `HEAD` has commits the origin doesn't have, even if it is also behind |
  | `behind-origin` | The origin has commits `HEAD` doesn't have |
  | `up-to-date` | None of the above |
  | `fetch-failed` | The fetch (or a later git call) failed; git's error goes to stderr as `{repo}: …` |

- With any `fetch-failed` repo, the other repos are still listed and the exit code is `1`.

### `rfleet mirror workspaces`

List every workspace in the mirror's workspace base dir

```
rfleet mirror workspaces
```

- Each line is `{workspace}  {dir}` in aligned columns, sorted by name. `{dir}` is absolute.
- A workspace is a folder directly under `workspace_base_dir` that holds
  `.rfleet/workspace.toml`; its name comes from that file. Other folders are skipped.
- Works from any folder once the mirror is found (cwd or `$RFLEET_MIRROR_DIR`), also when
  `workspace_base_dir` is outside the mirror.
- With `--json`, each entry also has `display_name`: the one set with
  [`workspace set-display-name`](#rfleet-workspace-set-display-name), or the workspace name.
- No workspaces (or no `workspace_base_dir` yet) prints nothing and exits `0`. An unreadable
  `workspace.toml` is an error naming the file.

### `rfleet mirror set-ws-template`

Use a repo as the root worktree of new workspaces

```
rfleet mirror set-ws-template <REPO>
```

| Argument / option | Description |
|-------------------|-------------|
| `<REPO>` | Repo name in the mirror |

- Sets `workspace_template_repo = true` on the repo's `[[repo]]` entry in `manifest.toml` and
  clears it on every other repo, so at most one repo is the template repo.
- The repo must be in the manifest and cloned. Otherwise the command exits `1` and the manifest
  is unchanged.
- Only workspaces created afterwards use it. To stop using it, delete the line from
  `manifest.toml`.
- stderr: `{repo}: new workspaces will be worktrees of this repo`.

### `rfleet mirror get-ws-template`

Print the workspace template repo, if one is set

```
rfleet mirror get-ws-template
```

- stdout: the repo with `workspace_template_repo = true` in `manifest.toml`.
- With none set, stdout is empty, stderr says `no workspace template repo set`, and the exit
  code is `0`. `--json` prints `{"ws-template": null}`.

### `rfleet mirror git`

Run a git command in each mirror repo

```
rfleet mirror [--repo <REPO>] git <ARGS>...
```

| Argument / option | Description |
|-------------------|-------------|
| `<ARGS>...` | The git command and its arguments |
| `--repo <REPO>` (on `mirror`) | Run `mirror git` in this repo only, not every repo |

- Runs `git {ARGS}` in each mirror clone, in manifest order. A `== {repo} ==` header goes to
  stderr first, and git's own output, prompts and stdin pass straight through.
- With `--repo`, runs only in that clone: `rfleet mirror --repo=api git pull origin main`. A
  repo not in the manifest is refused with `repo {repo} is not in the mirror manifest` (exit
  `1`) and git doesn't run.
- Every argument goes to git, hyphens included: `rfleet mirror git log --oneline -3`.
- `rfleet mirror git pull origin main` brings every clone up to date. Workspace symlinks point
  at these clones, so every workspace sees the change.
- Keeps going after a failure, then prints `git failed in: {repos}` and exits `1`. With no
  arguments it is a usage error (exit `2`).

## template

Manage templates: named sets of repos to add to a workspace together

### `rfleet template init`

Create a template (no-op if it exists)

```
rfleet template init <NAME>
```

| Argument / option | Description |
|-------------------|-------------|
| `<NAME>` | Template name |

Writes `.rfleet/templates/{name}.toml` in the mirror. stderr: `created template {name}` or
`already exists: template {name}`.

### `rfleet template add-repo`

Add a mirror repo to a template

```
rfleet template add-repo <TEMPLATE> <REPO>
```

| Argument / option | Description |
|-------------------|-------------|
| `<TEMPLATE>` | Template name |
| `<REPO>` | Repo name in the mirror |

The repo must already be in the manifest. Adding a repo twice is a no-op. Fails if the template
doesn't exist. stderr: `{template}: added {repo}`.

### `rfleet template ls`

List templates

```
rfleet template ls
```

stdout: one template name per line, sorted.

### `rfleet template describe`

List the repos in a template

```
rfleet template describe <NAME>
```

| Argument / option | Description |
|-------------------|-------------|
| `<NAME>` | Template name |

stdout: one repo name per line, in the order they were added.

## workspace

Manage workspaces: per-task directories of symlinked or worktree repos

| Option | Description |
|--------|-------------|
| `--workspace <NAME>` | Act on this workspace in the mirror's workspace base dir instead of the current one |

`--workspace` goes before the subcommand (`rfleet workspace --workspace=checkout-v2 ls`) and
works with every subcommand except [`init`](#rfleet-workspace-init), where it is a usage error
(exit `2`). The mirror is found as described under [Concepts](#concepts). An unknown name fails
with `workspace {NAME} not found`.

Errors when nothing is found:

- No mirror: `no .rfleet/manifest.toml found in {dir} or any parent, and $RFLEET_MIRROR_DIR is not set`.
- `$RFLEET_MIRROR_DIR` points at a directory without a manifest:
  `$RFLEET_MIRROR_DIR is {dir}, which has no .rfleet/manifest.toml`.
- No workspace and no `--workspace`:
  `no .rfleet/workspace.toml found in {dir} or any parent; pass --workspace <name> to pick one`.

### `rfleet workspace init`

Create a workspace under the mirror's workspace base dir

```
rfleet workspace init [OPTIONS] <NAME>
```

| Argument / option | Description |
|-------------------|-------------|
| `<NAME>` | Workspace name; also the branch name for its worktrees |
| `--ws-template <REPO>` | Create it from this mirror repo instead of the mirror's workspace template repo |

- Creates `{workspace base dir}/{name}/.rfleet/workspace.toml`. Running it again on an existing
  workspace changes nothing.
- `--ws-template` is optional. Without it, the mirror's workspace template repo is used (see
  [`mirror get-ws-template`](#rfleet-mirror-get-ws-template)), or none. With it, `{REPO}` is
  used for this workspace only, whether or not the mirror has a template; `manifest.toml` is not
  changed. `{REPO}` must be in the manifest and cloned, else the command exits `1` before
  anything else, even for an existing workspace, and creates nothing.
- With a workspace template repo set, the directory is first created as a worktree of that
  repo, on branch `{name}` from `origin/{default branch}`. It is recorded as the first
  `[[repo]]` entry with `type = "root"`. rfleet adds `/.rfleet/` and, as members are added,
  `/{repo}` to the template repo's `info/exclude`, so the root's `git status` never shows them.
  Creation is refused, and nothing is changed, when:
  - the directory exists and is not empty (`… is not empty`)
  - branch `{name}` already exists in the template repo, locally or on origin (see
    [`workspace edit`](#rfleet-workspace-edit))
  - `{name}` is the template repo's default branch
- stdout: the workspace's absolute path, so `cd "$(rfleet workspace init feat)"` works. stderr:
  `created workspace {name}` or `already exists: workspace {name}`.

### `rfleet workspace add-repo`

Add a mirror repo to this workspace as a read-only symlink

```
rfleet workspace add-repo [OPTIONS] <REPO>
```

| Argument / option | Description |
|-------------------|-------------|
| `<REPO>` | Repo name in the mirror |
| `--edit` | Create a worktree instead of a symlink |
| `--worktree-name <NAME>` | Branch for the worktree instead of the display name (needs --edit) |

- Without `--edit`, `{workspace}/{repo}` becomes a symlink to the mirror clone. With `--edit`,
  it becomes a worktree on `{branch}` (`--worktree-name`, else the default described under
  [`workspace edit`](#rfleet-workspace-edit)), created and
  checked exactly as [`workspace edit`](#rfleet-workspace-edit) does, and `worktree_name` is
  saved on its entry.
- `--worktree-name` without `--edit` is a usage error (exit `2`).
- A repo already in the workspace is left unchanged, whatever its type. If it is a symlink and
  `--edit` was given, stderr adds
  ``{repo}: is a symlink; use `rfleet workspace edit {repo}` to make it a worktree``.
- stderr: `{repo}: linked (read-only)`, `{repo}: worktree on branch {branch}`, or
  `{repo}: already in workspace, unchanged`.

### `rfleet workspace edit`

Replace a repo's symlink with a worktree on a branch named after the workspace's display name

```
rfleet workspace edit [OPTIONS] <REPO>
```

| Argument / option | Description |
|-------------------|-------------|
| `<REPO>` | Repo name in this workspace |
| `--worktree-name <NAME>` | Branch for the worktree instead of the display name |
| `--resume-remote-branch` | Start from origin/<branch> if it exists (a branch kept by --skip-remote-delete) |

- The branch `{branch}` is `--worktree-name` if given. Otherwise it is the repo's stored
  `worktree_name` (set when a forced `reset-repo` kept a branch), else the workspace's display
  name (`set-display-name`) converted to a branch name: lowercased, and every run of characters
  other than ASCII letters and digits turned into one `-` (`Login Fix!` → `login-fix`). If no
  display name is set, or the converted name is empty or the repo's default branch, it is the
  workspace name. `add-repo --edit` and `apply-template --edit` use the same default.
- The chosen name is saved as `worktree_name = "{branch}"` on the repo's `[[repo]]` entry in
  `workspace.toml`. Status checks and teardown use that branch.
- Fetches `origin` with `--prune`, so a branch GitHub deleted after a merge no longer counts.
- If `{branch}` exists on neither side, it is created from `origin/{default branch}` with
  `--no-track`, so a later `git push -u origin {branch}` goes to its own branch and not to the
  default.
- If the branch already exists, locally or on origin, the command is refused:
  `branch feat already exists locally in api; delete it or pick another name with --worktree-name`.
  The one exception is a branch this workspace's own forced `reset-repo` kept (marked
  `kept_branch = true` in `workspace.toml`). That branch is reused with its commits, locally if
  it is there and from `origin/{branch}` otherwise.
- `--resume-remote-branch` lifts the refusal for a branch that exists only on origin, such as
  one `reset-repo --skip-remote-delete` left behind while its PR is open: the worktree gets a
  local `{branch}` starting from `origin/{branch}`. With no `origin/{branch}` it starts from the
  default branch as usual. A local `{branch}` is still refused.
- With a kept branch, `--worktree-name` naming a different branch is refused, so the kept work
  is never silently dropped: ``{repo} has kept branch {branch} with unmerged work; run edit
  without --worktree-name to resume it, or delete the branch first``.
- If the worktree can't be created, the symlink is put back.
- Refused when `{branch}` equals the repo's default branch (e.g. a workspace named `main`), or
  is not a valid git branch name. Teardown deletes the branch, so this keeps it away from
  `main`.
- A repo that is already a worktree is left unchanged, even with a different
  `--worktree-name`. stderr: `{repo}: worktree on branch {branch}` or
  `{repo}: already in workspace, unchanged`.

### `rfleet workspace apply-template`

Add every repo in a template

```
rfleet workspace apply-template <TEMPLATE> [--edit]
```

| Argument / option | Description |
|-------------------|-------------|
| `<TEMPLATE>` | Template name |
| `--edit` | Create worktrees instead of symlinks |

Runs [`workspace add-repo`](#rfleet-workspace-add-repo) for each repo in the template, in order.
Repos already present are left as they are. stderr: one line per repo, as for `add-repo`.

### `rfleet workspace status-repo`

Print a repo's status

```
rfleet workspace status-repo <REPO>
```

| Argument / option | Description |
|-------------------|-------------|
| `<REPO>` | Repo name in this workspace |

stdout: one of the statuses below. For a worktree, `origin` is fetched first. The first rule
that matches wins:

| Status | When |
|--------|------|
| `clean` | The repo is a symlink |
| `local-dirty` | The worktree has uncommitted changes or untracked files |
| `clean-worktree` | `HEAD` is merged into `origin/{default branch}`, either as an ancestor or as a squash merge |
| `unmerged-change-on-remote` | `HEAD` is pushed to `origin/{branch}` but not merged |
| `local-only-committed-changes` | `HEAD` has commits that exist only locally |

**Squash merges.** A branch squash-merged on GitHub isn't an ancestor of `main`. `rfleet` builds
a temporary commit holding the branch's whole change since the merge base, then asks
`git cherry` whether an identical patch is already on `origin/{default branch}`. If it is, the
repo is `clean-worktree`. A commit added after the merge makes the patches differ, so the repo
is no longer `clean-worktree`.

The guards use this status:

| Status | `rm-repo`, `rm` without `--force` | `reset-repo`, `reset` without `--force` |
|--------|-----------------------------------|-----------------------------------------|
| `clean` | allowed | nothing to do |
| `clean-worktree` | allowed | allowed |
| `unmerged-change-on-remote` | refused (allowed with `--skip-remote-delete`) | refused (allowed with `--skip-remote-delete`) |
| `local-dirty`, `local-only-committed-changes` | refused | refused |

### `rfleet workspace ls`

List repos and their type

```
rfleet workspace ls [-l]
```

| Argument / option | Description |
|-------------------|-------------|
| `-l` | Also show each repo's status |

stdout: one row per repo in `workspace.toml` order, in aligned columns:
`{repo}  {root|worktree|symlink}`, plus `{status}` with `-l`. The root repo, if any, comes
first, and its status follows the same rules as a worktree's. Only `-l` touches git; it
fetches each worktree.

### `rfleet workspace rm-repo`

Remove a repo from this workspace

```
rfleet workspace rm-repo <REPO> [--force | --dry-run] [--skip-remote-delete]
```

| Argument / option | Description |
|-------------------|-------------|
| `<REPO>` | Repo name in this workspace |
| `--force` | Remove even if it has unmerged work |
| `--dry-run` | Only print the status; change nothing |
| `--skip-remote-delete` | Delete the branch locally but keep it on origin (e.g. an open PR); also allows repos whose work is all on origin |

- The root repo is refused with ``{repo} is this workspace's root; use `rfleet workspace rm` `` (exit `1`).
- A symlink is unlinked; the mirror clone is untouched.
- For a worktree, rfleet removes the worktree, deletes the local `{branch}` branch in the
  mirror clone, and deletes `origin/{branch}` if it still exists. A branch GitHub already
  auto-deleted is fine. The entry is then dropped from `workspace.toml`.
- A symlink whose branch a forced `reset-repo` kept keeps that branch, locally and on origin,
  and stderr says `{repo}: branch {branch} kept (unmerged work)`. A new workspace with the
  same name refuses to reuse it.
- Without `--force`, a status other than `clean` or `clean-worktree` is refused with
  `{repo} is {status}; pass --force to discard its changes` and nothing changes.
- With `--force` on such a repo, rfleet first prints what will be lost, then removes it:
  ```
  warning: api is local-dirty; this will lose:
    uncommitted: ?? new.txt
    unmerged commit: 1a2b3c4 wip
  ```
- `--dry-run` prints the status to stdout and exits `0` if the repo is removable, `1` if not.
  It can't be combined with `--force`.
- `--skip-remote-delete` deletes the local branch only and never `origin/{branch}`, and also lets
  `unmerged-change-on-remote` through without `--force`. See
  [Keeping the branch on origin](#keeping-the-branch-on-origin).
- stderr on success: `removed {repo}`.

### `rfleet workspace reset-repo`

Turn a worktree repo back into a symlink (deletes its branch once merged)

```
rfleet workspace reset-repo <REPO> [--force] [--skip-remote-delete]
```

| Argument / option | Description |
|-------------------|-------------|
| `<REPO>` | Repo name in this workspace |
| `--force` | Reset even if it has uncommitted or unmerged work (discards it) |
| `--skip-remote-delete` | Delete the branch locally but keep it on origin (e.g. an open PR); also allows repos whose work is all on origin |

- Removes the worktree and links the repo back to the mirror.
- Without `--force`, only `clean-worktree` passes, and its merged `{branch}` branch is
  deleted locally and on `origin`. Anything else is refused and nothing changes.
- With `--force` on unmerged work, rfleet prints the same loss warning as `rm-repo`.
  Uncommitted changes are lost, but the branch is kept, locally and on `origin`, and the repo is
  marked `kept_branch = true`, keeping its `worktree_name`. A later `workspace edit` in this
  workspace resumes it. A merged reset drops `worktree_name`, so the next `edit` starts over.
- With `--skip-remote-delete`, `unmerged-change-on-remote` (pushed, PR open) passes too. For it
  and for `clean-worktree`, the local branch is deleted and `origin/{branch}` is kept. The repo
  is not marked `kept_branch`; resume with `edit --resume-remote-branch`. See
  [Keeping the branch on origin](#keeping-the-branch-on-origin).
- A symlink repo is left as it is. The root repo is refused, as with `rm-repo`.
- stderr: `{repo}: back to symlink (merged branch {branch} deleted)`,
  `{repo}: back to symlink (branch {branch} kept)` or
  `{repo}: back to symlink (branch {branch} kept on origin)`.

#### Keeping the branch on origin

`--skip-remote-delete` (on `reset-repo`, `reset`, `rm-repo` and `rm`) is for resetting while a
PR is still open. rfleet never runs `git push origin --delete`, even with `--force`, and repos
that are `unmerged-change-on-remote` pass the guard. `local-dirty` and
`local-only-committed-changes` still need `--force`, because their work isn't on origin.

For each branch left on origin, rfleet asks `gh` (from the mirror clone) and prints one line:

| Situation | Line |
|-----------|------|
| Open PR, repo deletes branches on merge | `info: the branch {branch} will get auto-deleted after PR #{n} is merged` |
| Open PR, no auto-delete (or that setting can't be read) | `warning: make sure the PR #{n} is merged and delete the branch {branch} during merge or later manually` |
| No open PR | `warning: branch {branch} kept on origin with no open PR; delete it manually when you're done` |
| `gh` missing, logged out, or not GitHub | `warning: couldn't check for a PR on {branch} ({reason}); make sure it gets merged and the branch deleted` |

Nothing is printed when origin no longer has the branch. The checks are
`gh pr list --head {branch} --state open` and
`gh repo view --json deleteBranchOnMerge`. They never fail the command.

### `rfleet workspace reset`

Turn every worktree repo back into a symlink

```
rfleet workspace reset [--force] [--skip-remote-delete]
```

| Argument / option | Description |
|-------------------|-------------|
| `--force` | Also reset worktrees with uncommitted or unmerged work (discards it) |
| `--skip-remote-delete` | Delete the branch locally but keep it on origin (e.g. an open PR); also allows repos whose work is all on origin |

- Runs [`reset-repo`](#rfleet-workspace-reset-repo) on every worktree repo. The root repo is
  never touched.
- Without `--force`, repos that aren't `clean-worktree` are skipped, not refused. The rest are
  still reset, and the exit code is `1` if any repo was skipped.
- Each reset repo follows the `reset-repo` branch rules. With `--skip-remote-delete`,
  `unmerged-change-on-remote` repos are reset instead of skipped.
- stderr: one `reset-repo` line per reset repo, and
  `{repo}: left as worktree ({status}); pass --force to reset`.

### `rfleet workspace rm`

Delete this workspace

```
rfleet workspace rm [--force] [--skip-remote-delete]
```

| Argument / option | Description |
|-------------------|-------------|
| `--force` | Remove even if some repos have uncommitted or unmerged work (discards it) |
| `--skip-remote-delete` | Delete the branch locally but keep it on origin (e.g. an open PR); also allows repos whose work is all on origin |

- Checks every repo first. Without `--force`, if any repo is not removable, nothing changes and
  the error lists each blocker: `repos with unmerged work: api (local-dirty); pass --force to discard`.
- Then removes every repo as `rm-repo` does, deletes `.rfleet/`, and removes the workspace
  directory only if it is empty. Files rfleet didn't create are never deleted.
- With a root repo, the guard covers it too. Members go first, then the root worktree, which
  is the workspace directory itself, along with its branch locally and on origin. A root with
  uncommitted files is `local-dirty`, so they are only lost with `--force`, after the warning.
- With `--force`, the loss warning is printed for each repo that isn't removable.
- With `--skip-remote-delete`, every branch (the root's too) is deleted locally only, and
  `unmerged-change-on-remote` repos are removable.
- Kept branches survive, as with `rm-repo`, and are listed as
  `{repo}: branch {branch} kept (unmerged work)`.
- stderr: `removed workspace`, or
  `removed all repos; kept {dir} because it holds other files`.

### `rfleet workspace git`

Run a git command in each worktree repo

```
rfleet workspace git [--include-links] <ARGS>...
```

| Argument / option | Description |
|-------------------|-------------|
| `--include-links` | Also run in symlinked repos (these point at the shared mirror clone) |
| `<ARGS>...` | The git command and its arguments |

- Runs `git {ARGS}` in each repo in `workspace.toml` order. A `== {repo} ==` header goes to
  stderr, and git's own output and stdin pass straight through.
- Everything after the first argument goes to git, hyphens included:
  `rfleet workspace git log --oneline -3`. Put `--include-links` before the git command.
- Symlinked repos are skipped by default and listed afterwards. Running git in one acts on the
  shared mirror clone that every workspace sees.
- The root repo, if any, counts as a worktree and runs first.
- Keeps going after a failure, then prints `git failed in: {repos}` and exits `1`.

### `rfleet workspace set-display-name`

Set the workspace's display name (doesn't rename the folder or branches)

```
rfleet workspace set-display-name <NAME>
rfleet workspace set-display-name --clear
```

| Argument / option | Description |
|-------------------|-------------|
| `<NAME>` | Display name, any text |
| `--clear` | Remove the display name, so the workspace name is used again |

- Writes `display_name` under `[workspace]` in `workspace.toml`; nothing else changes. Running
  it again replaces the value.
- Surrounding whitespace is trimmed. An empty name, a name together with `--clear`, or neither
  is a usage error (exit `2`), and the file isn't touched.
- `--clear` removes the key; on a workspace without one it changes nothing.
- stdout: the resulting display name, as `get-display-name` prints it.

### `rfleet workspace get-display-name`

Print the workspace's display name (the workspace name if none is set)

```
rfleet workspace get-display-name
```

stdout: `display_name` from `workspace.toml`, or the workspace's `name` when it isn't set.
Pick another workspace with `rfleet workspace --workspace=<name> get-display-name`.

## print

Print one rfleet path or name, for scripts

Each prints one value and a newline on stdout, nothing else, so
`cd "$(rfleet print workspace-path)"` works. The mirror is found as for every other command
(cwd, a workspace's `manifest_dir`, then `$RFLEET_MIRROR_DIR`); the workspace is the one the cwd
is in, or `--workspace <NAME>`. Paths are absolute and match what `mirror workspaces` shows.

### `rfleet print mirror-path`

Print the absolute mirror directory path

```
rfleet print mirror-path
```

### `rfleet print workspace-base-path`

Print the absolute directory that holds all workspaces

```
rfleet print workspace-base-path
```

Prints the path even if the directory doesn't exist yet.

### `rfleet print workspace-name`

Print the resolved active workspace name

```
rfleet print workspace-name [--workspace <NAME>]
```

| Option | Description |
|--------|-------------|
| `--workspace <NAME>` | Print this workspace's name instead of the current one's; fails if it doesn't exist |

### `rfleet print workspace-path`

Print the absolute workspace directory path

```
rfleet print workspace-path [--workspace <NAME>]
```

| Option | Description |
|--------|-------------|
| `--workspace <NAME>` | Print this workspace's path instead of the current one's |

## completion

Generate shell completion scripts

### `rfleet completion zsh`

Print the zsh completion script

```
rfleet completion zsh > "${fpath[1]}/_rfleet"
```

Then restart the shell, or run `autoload -U compinit && compinit`.

## hook

Hooks for coding agents, used by the rfleet Claude Code plugin

### `rfleet hook pre-tool-use`

Claude Code PreToolUse hook: deny file edits in symlinked repos (event JSON on stdin)

```
rfleet hook pre-tool-use < event.json
```

- Reads a Claude Code PreToolUse event from stdin and takes the file from
  `tool_input.file_path` (or `tool_input.notebook_path`), relative to `cwd` if not absolute.
- Walks up from that file to the nearest `.rfleet/workspace.toml`. If the file is
  `{workspace}/{repo}/…` and `repo` is listed with `type = "symlink"`, stdout is a deny decision:

  ```json
  {"hookSpecificOutput": {"hookEventName": "PreToolUse", "permissionDecision": "deny",
    "permissionDecisionReason": "api is a read-only symlink to the shared mirror clone; … Run `rfleet workspace edit api --worktree-name <name>` first …"}}
  ```

- Everything else prints nothing, which allows the edit: worktree and root repos, files in the
  workspace folder itself, folders not listed in `workspace.toml`, files with no
  `.rfleet/workspace.toml` above them (including mirror clones), and events without a path.
- Malformed input or an unreadable `workspace.toml` also allows. The exit code is always `0`.
- The plugin's `hooks/hooks.json` runs it for `Edit|Write|MultiEdit|NotebookEdit` as
  `rfleet hook pre-tool-use 2>/dev/null || true`. If `rfleet` is missing or too old to have this
  command, the edit is allowed silently instead of blocked (Claude Code treats exit `2` from a
  PreToolUse hook as a block).

### `rfleet hook session-start`

Claude Code SessionStart hook: tell the agent it is in an rfleet workspace (event JSON on stdin)

```
rfleet hook session-start < event.json
```

- Reads a Claude Code SessionStart event from stdin and walks up from its `cwd` to the nearest
  `.rfleet/workspace.toml`.
- Inside a workspace, stdout is context for the agent: the workspace name and folder, each repo
  with its type (`api (symlink), web (worktree)`), and an instruction to load the `rfleet` skill
  before changing files in those repos:

  ```json
  {"hookSpecificOutput": {"hookEventName": "SessionStart",
    "additionalContext": "This session is in rfleet workspace `feat` at … Repos managed here: api (symlink), web (worktree). Before creating or changing any file in one of these repos, load the `rfleet` skill …"}}
  ```

- Outside a workspace, or on malformed input, it prints nothing. The exit code is always `0`.
- The plugin's `hooks/hooks.json` runs it on every session start as
  `rfleet hook session-start 2>/dev/null || true`.

## Files

All files are TOML. rfleet writes each through a temp file and a rename, so a crash never
leaves a half-written file.

`{mirror}/.rfleet/manifest.toml`

```toml
[manifest]
workspace_base_dir = "../dev-sandbox/workspaces"   # relative to the mirror, or absolute; ~ and $VAR expand

[[repo]]
name = "api"
default_branch = "main"
remote_url = "git@github.com:acme/api.git"

[[repo]]
name = "ws-root"
default_branch = "main"
remote_url = "git@github.com:acme/ws-root.git"
workspace_template_repo = true   # set by mirror set-ws-template; omitted otherwise
```

`{mirror}/.rfleet/templates/{name}.toml`

```toml
[template]
name = "backend"

[[repo]]
name = "api"
```

`{workspace}/.rfleet/workspace.toml`

```toml
[workspace]
name = "checkout-v2"
manifest_dir = "/Users/me/src/mirror"   # absolute when written; ~ and $VAR also work
display_name = "Checkout v2"   # set by set-display-name; omitted otherwise

[[repo]]
name = "ws-root"
type = "root"       # only when created from the template repo; always first
worktree_name = "checkout-v2"

[[repo]]
name = "api"
type = "worktree"
worktree_name = "checkout-v2"   # the worktree's branch; --worktree-name sets another

[[repo]]
name = "web"
type = "symlink"
worktree_name = "web-fix"       # on a symlink, only alongside kept_branch
kept_branch = true  # only after a forced reset-repo; omitted otherwise
```
