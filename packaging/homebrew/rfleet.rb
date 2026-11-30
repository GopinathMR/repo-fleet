# Homebrew formula template for rfleet. The release workflow fills in REPLACE_VERSION and
# both sha256 values from the release's .sha256 files, then pushes the result to
# GopinathMR/homebrew-tap as Formula/rfleet.rb. See docs/homebrew-tap.md.
class Rfleet < Formula
  desc "Mirror git repos once, then build lightweight multi-repo workspaces"
  homepage "https://github.com/GopinathMR/repo-fleet"
  license "Apache-2.0"

  depends_on :macos

  if Hardware::CPU.arm?
    url "https://github.com/GopinathMR/repo-fleet/releases/download/vREPLACE_VERSION/rfleet-macos-aarch64.tar.gz"
    sha256 "REPLACE_WITH_AARCH64_SHA256"
  else
    url "https://github.com/GopinathMR/repo-fleet/releases/download/vREPLACE_VERSION/rfleet-macos-x86_64.tar.gz"
    sha256 "REPLACE_WITH_X86_64_SHA256"
  end

  def install
    bin.install "rfleet"
    generate_completions_from_executable(bin/"rfleet", "completion", shells: [:zsh])
  end

  test do
    assert_match version.to_s, shell_output("#{bin}/rfleet --version")
  end
end
