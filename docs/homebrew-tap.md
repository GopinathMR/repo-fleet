# Publishing rfleet through a Homebrew tap

Homebrew can't download release assets from a private repo, so do this after
`repo-fleet` is public.

1. Make `GopinathMR/repo-fleet` public.
2. Tag a release: `git tag v0.1.0 && git push origin v0.1.0`. The Release workflow
   builds `rfleet-macos-aarch64.tar.gz` and `rfleet-macos-x86_64.tar.gz`, each with a
   `.sha256` file, and attaches them to the GitHub release.
3. Create the tap repo `GopinathMR/homebrew-tap` (the `homebrew-` prefix is required).
4. Copy `packaging/homebrew/rfleet.rb` to `Formula/rfleet.rb` in the tap. Set `version`
   and replace both `sha256` placeholders with the values from the release's `.sha256`
   files. Commit and push.
5. Check it on a clean machine: `brew install GopinathMR/tap/rfleet`, then `brew test rfleet`.
6. Users install with:

   ```sh
   brew install GopinathMR/tap/rfleet
   ```

   The formula also installs zsh completion (it runs `rfleet completion zsh`).

For each later release, repeat steps 2 and 4 with the new version and checksums.
