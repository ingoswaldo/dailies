# Releasing

Pushing a `vX.Y.Z` tag publishes a release ([ADR-0018](adr/0018-free-releases-without-the-apple-developer-program.md)). The release workflow, `.github/workflows/release.yml`, runs the steps in `scripts/release`:

1. **Preflight.** The tag must equal `[workspace.package] version` in `Cargo.toml`, and every secret below must be set. If not, the run fails before anything builds and names what is wrong.
2. **macOS.** It builds a universal `Dailies.app`: the core, the app, the clean URLs agent, and the `dailies` CLI in `Contents/Helpers`. It signs the app with Dailies' certificate under the hardened runtime and checks it with `codesign --verify --deep --strict` and `lipo`. Then it zips it as `Dailies-X.Y.Z.zip`, installs that with `install.sh`, and checks the cask with `brew style` and `brew audit`.
3. **Linux.** On Ubuntu 24.04 it builds `dailies-X.Y.Z-linux-x86_64.tar.gz` and installs it with `install.sh`. It packs the source as `dailies-X.Y.Z-source.tar.gz`, checks the formula, and builds the formula from that source with Homebrew.
4. **Publish.** It attests that this workflow built the assets, then creates the GitHub release `vX.Y.Z` with generated notes as a draft. It attaches both packages, the source, `install.sh` (with the version filled in) and `SHA256SUMS`, and publishes the release once they are all there. From then on nobody can replace its assets, as immutable releases are on (Settings › General › Releases), and its tag can't be moved or deleted. Anyone can check a download with `gh attestation verify <file> --repo ingoswaldo/dailies`.
5. **Tap.** It pushes `Casks/dailies.rb` and `Formula/dailies.rb`, with the new version and checksums, to [`ingoswaldo/homebrew-tap`](https://github.com/ingoswaldo/homebrew-tap).

A pull request into `main` (a release or hotfix) runs steps 2 and 3 as a **dry run**, whatever it changes, as the tag push after it builds what it merges: it signs ad hoc, and uploads the packages as workflow artifacts. Pull requests into `develop` don't run it; a branch that changes the release files can run it by hand. Run it by hand from the Actions tab (`workflow_dispatch`) to try a build without a release. Who tags and when is in [`.ai/rules/git-flow.md`](../.ai/rules/git-flow.md).

You can run the same steps locally with the same environment variables. For example, `scripts/release macos` then `scripts/smoke-install` on a Mac, or `scripts/release linux` then `scripts/smoke-install` on Ubuntu 24.04. The comment at the top of `scripts/release` lists every step.

## Secrets

All three are secrets of the `release` environment on `ingoswaldo/dailies` (Settings › Environments › release), which only tags matching `v*.*.*` may deploy to, so no workflow on a branch or pull request can read them. The workflow also finds them as plain repository secrets, but then every workflow can:

| Secret | What it is | Made by |
|---|---|---|
| `DAILIES_SIGNING_CERTIFICATE` | The self-signed code-signing certificate and its key, a `.p12` in base64 | `scripts/make-signing-certificate` |
| `DAILIES_SIGNING_CERTIFICATE_PASSWORD` | The `.p12`'s password | `scripts/make-signing-certificate` |
| `DAILIES_TAP_DEPLOY_KEY` | The private half of an SSH deploy key with write access to `ingoswaldo/homebrew-tap`, and to nothing else | `ssh-keygen` |

The workflow's own `GITHUB_TOKEN` publishes the release. Only the publish job gets `contents: write`.

## One-time setup

Do these steps in order before the first release. Until they're done, a tag push fails at preflight and publishes nothing.

1. **The signing certificate.** On a Mac, run the script, add the two secrets it prints, keep the `.p12` and its password in a password manager, and delete the folder:

   ```bash
   scripts/make-signing-certificate ~/dailies-signing
   ```

2. **The tap.** Create the public repository `ingoswaldo/homebrew-tap` with a README, then give the workflow a key that can write only to it:

   ```bash
   ssh-keygen -t ed25519 -N "" -C "dailies release" -f ~/dailies-tap-key
   gh repo deploy-key add ~/dailies-tap-key.pub --repo ingoswaldo/homebrew-tap --allow-write --title "dailies release"
   gh secret set DAILIES_TAP_DEPLOY_KEY --env release --repo ingoswaldo/dailies < ~/dailies-tap-key
   rm ~/dailies-tap-key ~/dailies-tap-key.pub
   ```

3. **Make `ingoswaldo/dailies` public.** Homebrew and `install.sh` download from its releases, which need no sign-in only then.

4. **A signed dry run.** A dry run in CI signs ad hoc, as only a release reaches the `release` environment. To check the certificate, run `scripts/release macos --signed` on a Mac with `DAILIES_SIGNING_CERTIFICATE` and its password set, and check that it says "signing with the Dailies certificate".

5. **The first release.** Follow the Release steps in `.ai/rules/git-flow.md`, then check the manual items below.

## Checking a release by hand

These are things CI can't check. Do them after the first release, and again whenever signing or packaging changes:

- The GitHub release has generated notes, both packages, the source, `install.sh` and `SHA256SUMS`. The tap has the new version and checksums.
- The release is marked immutable. Something wrong with it needs a new version: a rerun can't replace its assets. A run that failed before publishing, or only in the tap step, can be rerun with `gh run rerun <run-id> --failed`.
- On a Mac without Dailies, both on Apple Silicon and Intel: `brew install --cask ingoswaldo/tap/dailies` installs it. It opens from Finder with no Gatekeeper prompt, and `dailies session list` in a terminal reaches the app's host.
- `curl -fsSL https://github.com/ingoswaldo/dailies/releases/latest/download/install.sh | bash` does the same on a Mac, and on Ubuntu 24.04 (where it installs GTK, libadwaita and VTE with apt if they're missing). On another Linux distribution, `brew install ingoswaldo/tap/dailies` builds it.
- After the next release, `brew upgrade` picks it up, and a folder-access grant given to the previous version is still in place.
- Turning on clean URLs in the release build registers the agent. If it doesn't, open a `bug` issue for the `launchctl bootstrap` fallback (`docs/research/clean-urls-on-macos.md` §5).
- `brew uninstall --cask dailies` quits the app and leaves `~/.dailies`. `brew uninstall --zap --cask dailies` also unloads the clean URLs agent and removes `/etc/resolver/localhost`.

## Rotating

**The certificate** lasts 20 years. Replace it only if its key leaks or is lost: run `scripts/make-signing-certificate` again and replace both secrets. The next release has a new code identity, so macOS asks users again for the folder, automation and Keychain access they had granted.

**The deploy key** never expires. To replace it, add a new key to the tap as in step 2, replace the secret, then delete the old key under the tap's Settings › Deploy keys.
