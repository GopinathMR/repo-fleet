# Homebrew formula for rfleet. Copy into the tap repo as Formula/rfleet.rb.
# See docs/homebrew-tap.md. Update version and both sha256 values on every release
# (each release ships a .sha256 file next to each tarball).
class Rfleet < Formula
  desc "Mirror git repos once, then build lightweight multi-repo workspaces"
  homepage "https://github.com/GopinathMR/repo-fleet"
  version "0.1.0"
  license "Apache-2.0"

  on_arm do
    url "https://github.com/GopinathMR/repo-fleet/releases/download/v#{version}/rfleet-macos-aarch64.tar.gz"
    sha256 "REPLACE_WITH_AARCH64_SHA256"
  end

  on_intel do
    url "https://github.com/GopinathMR/repo-fleet/releases/download/v#{version}/rfleet-macos-x86_64.tar.gz"
    sha256 "REPLACE_WITH_X86_64_SHA256"
  end

  depends_on :macos

  def install
    bin.install "rfleet"
    generate_completions_from_executable(bin/"rfleet", "completion", shells: [:zsh])
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/rfleet --version")
  end
end
