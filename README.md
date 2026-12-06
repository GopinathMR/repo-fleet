# repo-fleet

`rfleet` is a CLI for working across many git repos at once, built to be driven by you and by
AI coding agents. It mirrors your repos once, then builds a small workspace per feature that
holds only the repos that feature needs. That way you can work across a set of repos as if
they were a monorepo.

## Why

A feature often touches more than one repo: an API and its client, a library and the app
that uses it, a service and its infra. Agents like Claude Code or Codex work best when they
are started in one directory that has exactly the code they need:

- **Too little context:** if the agent is started inside one repo, it can't see the caller,
  the contract, or the other half of the change. It guesses, or you paste code in by hand.
- **Too much context:** if the agent is started over a whole checkout of every repo, it
  wastes tokens searching code that is irrelevant and may edit repos it shouldn't.
- **Parallel work collides:** two agents (or you and an agent) working in the same clone
  fight over the branch and the working tree.

`rfleet` gives each feature its own directory. Each repo inside it is in one of two modes:

| Mode | What it is | Use it for |
|------|------------|------------|
| symlink | A link to the shared mirror clone. Cheap, and nothing is copied. | Repos the agent only reads, for context |
| worktree | A `git worktree` on a branch named after the workspace (or `edit --worktree-name`) | Repos the agent changes |

Start with every repo as a symlink, and run `edit` on a repo only when the change actually
needs it. The workspace stays small, each workspace's edits are on their own branches, and
many workspaces (one per agent) can run side by side off one mirror.

### Shared context at the workspace root

Agents also read files at the top of the directory they start in: `CLAUDE.md`, `AGENTS.md`,
`MEMORY.md`, hook scripts. Keep these in a repo of their own and mark it with
`rfleet mirror set-ws-template ws-root`. Every new workspace is then created as a worktree of
that repo, so each agent starts with the same instructions and accumulated memory. What it
learns can go back through a normal PR on the workspace's branch.

The member repos and `.rfleet/` never show up in the root's `git status`, because rfleet adds
them to the repo's git excludes. `workspace ls` lists the root first with type `root`, and
`workspace rm` removes it last.

### Teardown and branches

When the work is merged, `rfleet` checks whether it is safe to tear down. Status checks
handle squash merges, so a branch squash-merged on GitHub counts as merged without `--force`.
Tearing down deletes the workspace's branch locally and on origin, so the name can be reused.
If a branch named after the workspace already exists, `rfleet` refuses to build on it rather
than pick up stale work. The one exception is a branch the same workspace kept with
`reset-repo --force`; `edit` resumes that branch.

Done before the PR merges? `reset-repo --skip-remote-delete` (also on `reset`, `rm-repo`, `rm`)
deletes the branch locally but leaves it on origin, and allows a pushed, unmerged branch without
`--force`. It asks `gh` whether a PR is open and whether GitHub will delete the branch on merge,
and warns when you'll have to delete it yourself. `edit --resume-remote-branch` picks the branch
up again if a reviewer asks for changes.

## How it fits together

```
~/src/
├── mirror/                           # the mirror: one clone of every repo, nothing else
│   ├── .rfleet/
│   │   ├── manifest.toml             # repos + workspace_base_dir
│   │   └── templates/backend.toml    # named sets of repos
│   └── ws-root/  api/  web/  infra/  # clones on their default branch
└── dev-sandbox/workspaces/           # workspace_base_dir (default ../dev-sandbox/workspaces)
    └── checkout-v2/                  # one workspace per feature; itself a worktree of
        │                             #   ws-root (the template repo) on branch checkout-v2
        ├── CLAUDE.md  MEMORY.md      # shared agent context, from ws-root
        ├── .rfleet/workspace.toml
        ├── api   -> worktree on branch checkout-v2
        ├── web   -> ~/src/mirror/web (symlink, read-only context)
        └── infra -> ~/src/mirror/infra
```

Workspaces live beside the mirror, not inside it, so the mirror stays a plain directory of
clones. Point `workspace_base_dir` in the manifest elsewhere (relative or absolute) to move them.

Point your agent at `~/src/dev-sandbox/workspaces/checkout-v2/`. It sees the shared `CLAUDE.md` and
`MEMORY.md`, plus `api`, `web` and `infra` and nothing else. Its commits land on `checkout-v2`
in `api` (and in `ws-root`, if it updates the shared notes).

## Quick start

```sh
# 1. Mirror the repos (once). --scan-dir imports repos you already have cloned.
rfleet mirror init ~/src/mirror
cd ~/src/mirror
rfleet mirror add-repo acme/api
rfleet mirror add-repo acme/web
rfleet mirror add-repo git@github.com:acme/infra.git
rfleet mirror add-repo acme/ws-root              # CLAUDE.md, MEMORY.md, hooks
rfleet mirror set-ws-template ws-root            # new workspaces start as a worktree of it

# Keep the mirror current; every workspace's symlinks see these clones.
rfleet mirror ls -l                              # api  acme/api  behind-origin ...
rfleet mirror git pull origin main
rfleet mirror --repo=api git log --oneline -3    # just one repo

# 2. Optional: save a repo set you reuse as a template.
rfleet template init backend
rfleet template add-repo backend api
rfleet template add-repo backend infra

# 3. Make a workspace for the feature.
cd "$(rfleet workspace init checkout-v2)"
rfleet workspace apply-template backend
rfleet workspace add-repo web
rfleet workspace edit api            # api becomes a worktree on branch checkout-v2
rfleet workspace edit infra --worktree-name fix/infra-dns   # or pick the branch name

# 4. Work, or start an agent here. Run git in every worktree repo at once:
rfleet workspace git status -sb
rfleet workspace git push -u origin HEAD    # each repo pushes its own branch

# 5. After the PR merges, tear down.
rfleet workspace ls -l               # each repo's status
rfleet workspace rm                  # refuses if anything would be lost
```

Commands work from anywhere inside a workspace, including from inside a symlinked repo. From
any other directory, set `RFLEET_MIRROR_DIR` to the mirror and pick a workspace with
`rfleet workspace --workspace=<name> …`. Without a template repo, step 3 creates a plain directory instead of a `ws-root` worktree.

## Repo status

`workspace status-repo`, `ls -l`, and the teardown guards use the same rules (first match wins):

| Status | Meaning | `rm-repo` / `rm` | `reset-repo` |
|--------|---------|------------------|--------------|
| `clean` | Symlink | yes | n/a |
| `local-dirty` | Uncommitted or untracked changes | needs `--force` | needs `--force` |
| `clean-worktree` | Everything is merged into the default branch, including squash merges | yes | yes |
| `unmerged-change-on-remote` | Pushed to its branch on origin, not merged yet | needs `--force` or `--skip-remote-delete` | needs `--force` or `--skip-remote-delete` |
| `local-only-committed-changes` | Commits that exist only locally | needs `--force` | needs `--force` |

A root repo follows the worktree rules, but only `workspace rm` removes it; `rm-repo`,
`reset-repo` and `reset` leave it alone. `rfleet mirror ls -l` gives each mirror clone a
separate status against origin: `up-to-date`, `behind-origin`, `ahead-of-origin`,
`local-dirty`, or `fetch-failed`.

`--force` prints what it is about to throw away before doing it. `rm-repo --dry-run` prints the
status and changes nothing. `workspace rm` only deletes files `rfleet` created. If you left
other files in the workspace directory, it keeps the directory.

## Commands

```
rfleet mirror     init [dir] [--scan-dir dir] | add-repo <owner/name|url> | ls [-l]
                  [--repo <repo>] git <args>... | workspaces | set-ws-template <repo>
rfleet template   init <name> | add-repo <template> <repo> | ls | describe <name>
rfleet workspace  init <name> | add-repo <repo> [--edit [--worktree-name n]]
                  edit <repo> [--worktree-name n] [--resume-remote-branch]
                  apply-template <name> | status-repo <repo> | ls [-l]
                  git [--include-links] <args>...
                  rm-repo <repo> [--force|--dry-run] [--skip-remote-delete]
                  reset-repo <repo> [--force] [--skip-remote-delete]
                  reset [--force] [--skip-remote-delete] | rm [--force] [--skip-remote-delete]
rfleet completion zsh
rfleet hook pre-tool-use | session-start   # for the Claude Code plugin; event JSON on stdin
```

Add `--json` to any mirror, template or workspace command to get its result as one line of
JSON on stdout, and errors as JSON on stderr, for scripts and other tools.

Every command, option, output line and file format is described in
[docs/cli-reference.md](docs/cli-reference.md).

`--verbose` (on any command) echoes each git command to stderr as `+ git …`. Data goes to stdout
and messages go to stderr, so output is easy for scripts and agents to parse. Exit code `0` means
success, `1` means refused or failed, and `2` means bad usage.

## Install

Homebrew (macOS, Apple Silicon and Intel; installs zsh completion too):

```sh
brew install GopinathMR/tap/rfleet
```

From source:

```sh
cargo install --git https://github.com/GopinathMR/repo-fleet rfleet-cli
rfleet completion zsh > "${fpath[1]}/_rfleet"   # zsh completion
```

Prebuilt tarballs are on the [releases page](https://github.com/GopinathMR/repo-fleet/releases).
Every release updates the tap automatically; see [docs/homebrew-tap.md](docs/homebrew-tap.md).

Needs `git` on `PATH`. The `gh` CLI is not required.

### Claude Code plugin

The `rfleet` plugin teaches Claude Code to work inside a workspace:

```
/plugin marketplace add GopinathMR/repo-fleet
/plugin install rfleet@repo-fleet
```

It applies only to repos listed in a parent `.rfleet/workspace.toml`. Before editing a symlinked
repo, Claude runs `rfleet workspace edit {repo} --worktree-name {name}` with a branch name that
fits the change. When a session starts inside a workspace, a hook tells Claude which repos
rfleet manages so it loads the skill before the first edit. Another hook blocks Edit/Write on symlinked repos, so the shared mirror clone is never
changed by accident. After a PR from a clean worktree merges, Claude pulls the mirror clone and
runs `reset-repo` to turn the repo back into a symlink. The plugin needs rfleet 0.2.0 or later,
and `gh` for the PR steps. Its files are in [`plugins/rfleet`](plugins/rfleet).

## Crates

| Crate | What it is |
|-------|------------|
| `crates/rfleet` | Library with all behavior. Resolve a `Mirror` or `Workspace` handle once, then call operations on it, so other tools (an app, an agent harness) can use it without shelling out to the CLI. |
| `crates/rfleet-cli` | The `rfleet` binary: clap parsing and printing over the library. |

```rust
let ws = rfleet::Workspace::discover(&cwd)?;
for state in ws.repo_states()? {
    println!("{}  {}", state.name, state.status);
}
```

## Development

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all
```

Tests use local bare repos as `origin` and need no network.
