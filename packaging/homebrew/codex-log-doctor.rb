class CodexLogDoctor < Formula
  desc "Content-blind diagnostics for Codex SQLite logging"
  homepage "https://github.com/__REPOSITORY__"
  version "__VERSION__"
  license any_of: ["MIT", "Apache-2.0"]

  on_macos do
    if Hardware::CPU.arm?
      url "https://github.com/__REPOSITORY__/releases/download/__TAG__/codex-log-doctor-aarch64-apple-darwin.tar.gz"
      sha256 "__MACOS_ARM64_SHA256__"
    else
      url "https://github.com/__REPOSITORY__/releases/download/__TAG__/codex-log-doctor-x86_64-apple-darwin.tar.gz"
      sha256 "__MACOS_X64_SHA256__"
    end
  end

  on_linux do
    url "https://github.com/__REPOSITORY__/releases/download/__TAG__/codex-log-doctor-x86_64-unknown-linux-gnu.tar.gz"
    sha256 "__LINUX_SHA256__"
  end

  def install
    bin.install "codex-log-doctor", "codex-log-agent", "codex-log-bench"
  end

  test do
    assert_match "__VERSION__", shell_output("#{bin}/codex-log-doctor --version")
  end
end
