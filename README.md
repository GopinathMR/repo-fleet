# repo-fleet

`rfleet` mirrors a set of git repos once, then builds lightweight multi-repo
workspaces from them. Repos you only read are symlinks to the mirror; repos you
edit become git worktrees on a branch named after the workspace.

## Install

From source (the repo is private for now, so let cargo use your git credentials):

```sh
CARGO_NET_GIT_FETCH_WITH_CLI=true cargo install --git https://github.com/GopinathMR/repo-fleet rfleet-cli
```

Homebrew, once the repo is public and the tap exists (see [docs/homebrew-tap.md](docs/homebrew-tap.md)):

```sh
brew install GopinathMR/tap/rfleet
```

zsh completion:

```sh
rfleet completion zsh > "${fpath[1]}/_rfleet"
```

## Crates

| Crate | What it is |
|-------|------------|
| `crates/rfleet` | Library with all behavior. Resolve a `Mirror` or `Workspace` handle once, then call operations on it. |
| `crates/rfleet-cli` | The `rfleet` binary: clap parsing and printing over the library. |

## Development

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo test --all
```
