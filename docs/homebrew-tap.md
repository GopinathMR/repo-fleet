# Homebrew tap

rfleet is published through the tap [`GopinathMR/homebrew-tap`](https://github.com/GopinathMR/homebrew-tap):

```sh
brew install GopinathMR/tap/rfleet
```

The formula also installs zsh completion (it runs `rfleet completion zsh`).

## How a release reaches the tap

Pushing a `v*` tag runs `.github/workflows/release.yml`:

1. `build` makes `rfleet-macos-aarch64.tar.gz` and `rfleet-macos-x86_64.tar.gz`, each with a
   `.sha256` file.
2. `release` attaches them to the GitHub release.
3. `tap` runs `packaging/homebrew/render.sh {version} {aarch64 sha} {x86_64 sha}` over the
   template `packaging/homebrew/rfleet.rb` and pushes the result to the tap as
   `Formula/rfleet.rb`. Users get it with `brew upgrade rfleet`.

To cut a release:

1. Bump `version` in the root `Cargo.toml` (and run `cargo build` so `Cargo.lock` follows), and
   the same version in `plugins/rfleet/.claude-plugin/plugin.json` (a test checks they match).
2. Merge to `main`, then `git tag -a vX.Y.Z -m "rfleet X.Y.Z" && git push origin vX.Y.Z`.
3. Check that the `tap` job is green and that `brew upgrade rfleet && rfleet --version` reports the
   new version.

## Credentials

The `tap` job pushes with an SSH deploy key that has write access to `homebrew-tap` only:

- The public key is a deploy key on `GopinathMR/homebrew-tap` ("repo-fleet release workflow").
- The private key is the `HOMEBREW_TAP_DEPLOY_KEY` secret on `GopinathMR/repo-fleet`.

To rotate it:

```sh
ssh-keygen -t ed25519 -N "" -f /tmp/tapkey
gh repo deploy-key add /tmp/tapkey.pub -R GopinathMR/homebrew-tap --title "repo-fleet release workflow" --allow-write
gh secret set HOMEBREW_TAP_DEPLOY_KEY -R GopinathMR/repo-fleet < /tmp/tapkey
rm /tmp/tapkey /tmp/tapkey.pub
# then delete the old key: gh repo deploy-key list / delete -R GopinathMR/homebrew-tap
```

## Fixing the formula by hand

Edit `packaging/homebrew/rfleet.rb` here, not only in the tap, or the next release overwrites
the fix. To try a change locally before releasing:

```sh
packaging/homebrew/render.sh 0.1.1 {aarch64 sha} {x86_64 sha} > "$(brew --repository GopinathMR/tap)/Formula/rfleet.rb"
brew reinstall GopinathMR/tap/rfleet && brew test rfleet && brew audit --strict GopinathMR/tap/rfleet
git -C "$(brew --repository GopinathMR/tap)" checkout -- Formula/rfleet.rb   # undo the local edit
```
