# Free releases without the Apple Developer Program

Dailies is free, so it doesn't join the paid Apple Developer Program: without it there is no Developer ID and no notarization. Pushing a `vX.Y.Z` tag runs `.github/workflows/release.yml`, which builds one **universal** `Dailies.app` (Apple Silicon and Intel) and an x86_64 Linux tarball. The app is signed with a long-lived **self-signed certificate** that Dailies owns (`scripts/make-signing-certificate`), and the `dailies` CLI ships inside it. The workflow publishes both packages as the tag's GitHub release, with an `install.sh` and their checksums. It then updates a cask (macOS) and a formula (Linux) in our own tap, `ingoswaldo/homebrew-tap`. The repository is public, so Homebrew and `curl` can download from its releases.

Users install in one of three ways:

- macOS: `brew install --cask ingoswaldo/tap/dailies`. The cask removes the quarantine flag, so the unnotarized app opens without a Gatekeeper prompt. The cask's `sha256` still checks the download.
- Linux: `brew install ingoswaldo/tap/dailies`. The formula builds from the release's source with Homebrew's own GTK, so it works on any distribution Homebrew supports.
- Either system: `curl -fsSL https://github.com/ingoswaldo/dailies/releases/latest/download/install.sh | bash`. On macOS it installs the app into `/Applications` and links the CLI into `~/.local/bin`. On Linux it installs the tarball as `scripts/install-linux` would, adding GTK 4, libadwaita and VTE with `sudo apt-get` when they're missing. It checks every download against `SHA256SUMS`, and stops when Homebrew installed Dailies.

## Considered Options

- **The Apple Developer Program, Developer ID and notarization.** Rejected for now: it costs a yearly fee for a free app. The way back stays short: `scripts/release macos` takes the signing identity from one setting, so enrolling means swapping in the Developer ID certificate and adding a `notarytool` and `stapler` step. Nothing else in the pipeline changes.
- **Ad-hoc signing.** Rejected: every build would get a new code identity, so macOS would forget folder, automation and Keychain grants on every upgrade. With one certificate for every release, the designated requirement stays the same and those grants survive `brew upgrade`.
- **The official `homebrew/cask`.** Not possible: it doesn't take apps that fail Gatekeeper.
- **A cask in this repository** (`brew tap ingoswaldo/dailies <url>`). Rejected: a tap named `homebrew-tap` gives the short `ingoswaldo/tap/...` names, and it can hold other tools later.
- **A standalone CLI download, or a CLI formula on macOS.** Rejected: the CLI is only a client of the app's host (ADR-0001), so one install and one version for both is simpler.
- **One build per architecture.** Rejected: one universal app is one package and one cask, with no `depends_on arch:`. The core and the CLI are universal too.
- **`.deb` or AppImage for Linux.** Not yet: the tarball covers Ubuntu 24.04 and newer through `install.sh`, and the Homebrew formula covers the rest. A `.deb` can follow if users ask.
- **Publishing by hand** (`gh release create`, as `v0.1.0` was). Rejected: the tag push publishes, so no release goes out without the checks, and none is signed ad hoc.

## Consequences

- Downloads that macOS quarantines, such as one through a browser, need **Open Anyway** in System Settings › Privacy & Security once, or `xattr -dr com.apple.quarantine /Applications/Dailies.app`. The cask and `install.sh` avoid this.
- The certificate is a CI secret, and losing it means a new code identity. Rotating it costs users their macOS grants once (`docs/releasing.md`).
- Homebrew runs a cask's `uninstall` stanza on every upgrade, so it only quits the app. Turning off clean URLs (their LaunchAgent and `/etc/resolver/localhost`) is in `zap` instead, and `install.sh --uninstall` does it too. Nothing ever deletes `~/.dailies`.
- Whether `SMAppService` registers the clean URLs agent from a self-signed app is checked by hand on the first release. If it doesn't, the release still ships: clean URLs are opt-in.
- The Linux tarball links the system's GTK 4.14, libadwaita 1.5, VTE 0.76 and glibc 2.39, the Ubuntu 24.04 floor (ADR-0017). Older systems use the Homebrew formula or `scripts/install-linux`.
- The workflow's dry run runs on pull requests into `main`, whatever they change, and not on pull requests into `develop`. A change to the release files is first checked by the release pull request, or by a run by hand on its branch. It builds, signs ad hoc, runs `install.sh` against the packages, and checks the cask and formula with `brew style` and `brew audit`. It also builds the formula from source. It publishes nothing.
