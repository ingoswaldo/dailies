# The Dailies cask for macOS, in the ingoswaldo/homebrew-tap tap (ADR-0018). A template:
# `scripts/release cask` fills in the version, the zip's checksum and the releases URL, and
# the release workflow pushes the result to the tap's Casks/dailies.rb.
cask "dailies" do
  version "@VERSION@"
  sha256 "@SHA256@"

  url "@RELEASES_URL@/download/v#{version}/Dailies-#{version}.zip"
  name "Dailies"
  desc "Running full-stack environment for every coding-agent session"
  homepage "https://github.com/ingoswaldo/dailies"

  livecheck do
    url :url
    strategy :github_latest
  end

  depends_on macos: ">= :sonoma"

  app "Dailies.app"
  binary "#{appdir}/Dailies.app/Contents/Helpers/dailies"

  # Signed with Dailies' own certificate, not notarized: without the quarantine flag macOS
  # opens it with no Gatekeeper prompt. The sha256 above has already checked the download.
  postflight do
    system_command "/usr/bin/xattr",
                   args: ["-dr", "com.apple.quarantine", "#{appdir}/Dailies.app"]
  end

  # Homebrew runs `uninstall` on every upgrade too, so it only quits the app: clean URLs
  # stay set up across upgrades. `zap` turns them off.
  uninstall quit: "dev.dailies.Dailies"

  # Never ~/.dailies: it holds the sessions' worktrees, which may have uncommitted work, and
  # their databases.
  zap launchctl: "dev.dailies.clean-urls",
      delete:    "/etc/resolver/localhost",
      trash:     [
        "~/Library/Application Support/Dailies",
        "~/Library/Caches/dev.dailies.Dailies",
        "~/Library/HTTPStorages/dev.dailies.Dailies",
        "~/Library/Preferences/dev.dailies.Dailies.plist",
        "~/Library/Saved Application State/dev.dailies.Dailies.savedState",
      ]

  caveats <<~EOS
    Dailies is signed with its own certificate, not notarized by Apple: this cask removes
    the quarantine flag so it opens without a Gatekeeper prompt.

    If you turned on clean URLs, turn them off in Settings before uninstalling, or
    uninstall with `brew uninstall --zap --cask dailies`, which removes their background
    item and /etc/resolver/localhost. Neither touches ~/.dailies, where your sessions'
    worktrees and databases live.
  EOS
end
