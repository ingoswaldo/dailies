# The Dailies formula for Linux, in the ingoswaldo/homebrew-tap tap (ADR-0018). macOS gets
# the cask instead. A template: `scripts/release formula` fills in the version, the source
# tarball's checksum and the releases URL, and the release workflow pushes the result to
# the tap's Formula/dailies.rb.
class Dailies < Formula
  desc "Running full-stack environment for every coding-agent session"
  homepage "https://github.com/ingoswaldo/dailies"
  url "@RELEASES_URL@/download/v@VERSION@/dailies-@VERSION@-source.tar.gz"
  sha256 "@SHA256@"
  license "MIT"

  livecheck do
    url :stable
    strategy :github_latest
  end

  depends_on "blueprint-compiler" => :build
  depends_on "pkgconf" => :build
  depends_on "rust" => :build
  depends_on "glib"
  depends_on "gtk4"
  depends_on "libadwaita"
  depends_on :linux
  depends_on "vte3"

  def install
    system "cargo", "build", "--release", "--locked", "-p", "dailies-cli", "-p", "dailies-linux"
    bin.install "target/release/dailies", "target/release/dailies-linux"

    app_id = "dev.dailies.Dailies"
    desktop = File.read("apps/linux/app/data/#{app_id}.desktop")
    (share/"applications/#{app_id}.desktop").write desktop.sub(/^Exec=.*$/, "Exec=#{opt_bin}/dailies-linux")
    (share/"icons").install "apps/linux/app/data/icons/hicolor"
  end

  def caveats
    <<~EOS
      To see Dailies in your desktop's application menu, add Homebrew's share folder to
      XDG_DATA_DIRS, for example in ~/.profile, then log in again:

        export XDG_DATA_DIRS="#{HOMEBREW_PREFIX}/share:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"

      Or start it from a terminal with `dailies-linux`.
    EOS
  end

  test do
    assert_equal "dailies #{version}", shell_output("#{bin}/dailies --version").strip
  end
end
