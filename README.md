<p align="center">
  <img src="design/logo/app-icon.svg" alt="Dailies" width="128">
</p>

<h1 align="center">Dailies</h1>

<p align="center"><strong>Watch every agent's work run before it makes the cut.</strong></p>

Dailies is a desktop app for macOS and Linux that turns every coding-agent session into a running copy of your full-stack web app. You open it in your own browser, judge it, and keep or cut it. In film, "dailies" are the raw footage reviewed each day to decide what makes the cut.

It works with the agents you already use (Claude Code, Codex, Gemini CLI, OpenCode, or any CLI agent) and alongside the tools you already run (Sail, Valet, Herd, Docker). It is free and open source, with no account, no telemetry and no backend.

> **Status:** early development. Dailies has two MVPs, one for macOS and one for Linux; Linux is tested on Ubuntu 24.04 with GNOME. [Install](#install) a release, or [build it from source](#build-from-source).

## The problem

Agents write code faster than you can run and judge it. Trying an agent's branch of a full-stack web app means:

- Gitignored files such as `.env` and certificates are missing from a new worktree.
- Dependencies (`vendor`, `node_modules`) must be installed again.
- Every branch shares one database, so one branch's migrations break another's.
- Dev servers, queue workers and Vite collide on ports.
- Sessions, cookies and CSRF break when the URL changes.

So most branches get judged by reading a diff, not by using the app.

## What the MVP does

Each **worktree session**, an agent or you working on its own branch in its own git worktree, becomes a complete, running copy of your app. A **single session** lets an agent work in your main checkout, which keeps running however you run it today. The MVP supports Laravel projects first.

- **Projects and sessions**: add a git repository as a project, then start sessions on new or existing branches.
- **A running environment per session**: env files copied, dependencies cloned or installed, its own database (SQLite or MySQL, cloned, empty or shared), its own ports and background processes, and its own HTTPS URL such as `https://feat-x.shop.localhost`.
- **The agent's terminal**: run any CLI agent in the session, see whether it is working or waiting for you, and resume its conversation later.
- **Status and logs**: every process's state and output, with crashed processes restarted on their own.
- **Changes**: live diffs of what the agent changed, with staging, commit, and push.
- **Keep, Cut, Stop, End**: keep a session by merging its branch, or through a pull request on GitHub or GitLab; cut it to remove everything Dailies created; stop it to free its resources and start it again later.
- **Open anywhere**: in your browser, your editor, or a shell inside the session.
- **Clean URLs** (opt-in, macOS only): session URLs without a port, which Safari, Node and PHP resolve too.

Everything Dailies writes lives in `~/.dailies`. The same core runs from the [`dailies` command line](docs/cli.md).

**On Linux**, Dailies differs from macOS in three ways:

- No clean URLs: session URLs keep the port, such as `https://feat-x.shop.localhost:7443`.
- Closing the window quits Dailies, which stops every session's environment; it asks first while any is running.
- The certificate authority is trusted in your own NSS databases, which Chrome, Chromium and Firefox read, without `sudo`.

## What's next

- **M2, any stack**: Rails, Node and Django presets, PostgreSQL and MariaDB, idle auto-stop.
- **M3, agents and compare**: the same prompt to several agents, side-by-side compare, review comments sent back to the agent.
- **M5, Windows**: a Windows app.

The full scope is in the [requirements](docs/requirements/requirements.md#11-milestones).

## Install

Releases install with [Homebrew](https://brew.sh) from Dailies' tap, [`ingoswaldo/homebrew-tap`](https://github.com/ingoswaldo/homebrew-tap). On macOS 14 or later:

```bash
brew install --cask ingoswaldo/tap/dailies
```

On Linux, Homebrew builds it from source:

```bash
brew install ingoswaldo/tap/dailies
```

Either way, you can also tap first and use the short name: `brew tap ingoswaldo/tap`, then `brew install --cask dailies` on macOS or `brew install dailies` on Linux. `brew upgrade` picks up new releases. The [tap's README](https://github.com/ingoswaldo/homebrew-tap#readme) also covers adding Dailies to the Linux application menu and uninstalling.

### Without Homebrew

One command installs the latest release on macOS or Linux (x86_64, Ubuntu 24.04 or newer), and upgrades it when you run it again:

```bash
curl -fsSL https://github.com/ingoswaldo/dailies/releases/latest/download/install.sh | bash
```

On macOS it puts Dailies in `/Applications`. On Linux it puts the app and `dailies` in `~/.local/bin` and adds Dailies to the application menu, installing GTK 4, libadwaita and VTE with `sudo apt-get` if they're missing. Either way, the `dailies` command line goes in `~/.local/bin`. Add `| bash -s -- --version 0.2.0` to install a given release, or `| bash -s -- --uninstall` to remove it. Uninstalling never touches `~/.dailies`, where your sessions' worktrees and databases live.

Dailies is signed with its own certificate but not notarized by Apple ([why](docs/adr/0018-free-releases-without-the-apple-developer-program.md)). Homebrew and the script remove the quarantine flag for you. If you download `Dailies-X.Y.Z.zip` from the [releases](https://github.com/ingoswaldo/dailies/releases) with a browser instead, macOS blocks it the first time you open it. Allow it once in System Settings › Privacy & Security › Open Anyway, or run:

```bash
xattr -dr com.apple.quarantine /Applications/Dailies.app
```

## Build from source

### macOS

You need:

- macOS 14 or later
- Xcode with its command-line tools
- Rust 1.96 or later, from [rustup](https://rustup.rs)

```bash
git clone https://github.com/ingoswaldo/dailies.git
cd dailies
scripts/build-apple --debug                 # the Rust core as an XCFramework, with its Swift bindings
swift build --package-path apps/macos
apps/macos/.build/debug/Dailies
```

### Linux

Tested on Ubuntu 24.04 with GNOME. Other distributions may work, with their own package names. You need:

- GTK 4.14 or later
- libadwaita 1.5 or later
- VTE for GTK 4, 0.76 or later
- blueprint-compiler 0.12 or later
- build-essential and pkg-config
- Rust 1.96 or later, from [rustup](https://rustup.rs)

On Ubuntu 24.04:

```bash
sudo apt install build-essential pkg-config libgtk-4-dev libadwaita-1-dev \
  libvte-2.91-gtk4-dev blueprint-compiler
```

Then build and install Dailies for your user, without `sudo`:

```bash
git clone https://github.com/ingoswaldo/dailies.git
cd dailies
scripts/install-linux
```

`scripts/install-linux` checks for the packages above and for Rust, and names any that are missing. It installs:

- the app, `dailies-linux`, and the command line, `dailies`, in `~/.local/bin`
- the `.desktop` entry in `~/.local/share/applications`, so Dailies shows in the application menu
- the icons in `~/.local/share/icons/hicolor`

The applications and icons folders are under `XDG_DATA_HOME` instead when you set it. To upgrade, `git pull` and run `scripts/install-linux` again; it replaces Dailies in place, even while it runs.

## Trust the certificate authority

Session URLs are HTTPS, with certificates from a local certificate authority Dailies creates. Trust it once so browsers accept them:

- **macOS**: Install certificate in Settings › Domains & HTTPS. It adds the certificate authority to your login keychain and asks for your password.
- **Linux**: Trust in Settings › Certificate Authority. It adds the certificate authority to your NSS databases: the shared one Chrome and Chromium read, and each Firefox profile's. It needs `certutil` (`sudo apt install libnss3-tools` on Ubuntu), and shows the command that trusts it system-wide too, for tools that don't read those databases.

`dailies trust` does the same from [the command line](docs/cli.md) while Dailies runs, and `dailies trust --remove` undoes it. Every install above puts `dailies` on your `PATH` except the macOS source build; build it there as [its guide](docs/cli.md) says. If an older Dailies made your certificate authority, `dailies trust` also says how to replace it with one that can vouch only for `localhost` names.

## Uninstall

If you trusted the certificate authority, undo that first, while Dailies runs: `dailies trust --remove`. On macOS you can instead delete Dailies Development CA in Keychain Access.

Then remove Dailies the way you installed it:

- **Homebrew**: `brew uninstall dailies` on Linux. On macOS, `brew uninstall --cask dailies`, or `brew uninstall --zap --cask dailies` if you turned clean URLs on: it also removes their background item and `/etc/resolver/localhost`.
- **The install script**: `curl -fsSL https://github.com/ingoswaldo/dailies/releases/latest/download/install.sh | bash -s -- --uninstall`. On macOS it turns clean URLs off too.
- **From source on macOS**: if you turned clean URLs on, turn them off first in Settings › Domains & HTTPS; otherwise remove `/etc/resolver/localhost` by hand, [as the command line guide shows](docs/cli.md), or `*.localhost` lookups take 30 seconds to fail on macOS 14 and 15. Then delete the `dailies` folder you cloned: everything the build made is inside it.
- **From source on Linux**: delete what `scripts/install-linux` installed:

  ```bash
  rm ~/.local/bin/dailies ~/.local/bin/dailies-linux
  rm ~/.local/share/applications/dev.dailies.Dailies.desktop
  rm ~/.local/share/icons/hicolor/*/apps/dev.dailies.Dailies.*
  ```

  With `XDG_DATA_HOME` set, the last two are under it instead of `~/.local/share`.

None of these touch `~/.dailies`. `rm -rf ~/.dailies` removes Dailies' data too: its store of projects and sessions, the session worktrees and the certificate authority. To also remove what Dailies made outside it, such as worktree sessions' branches and session databases on a MySQL server, cut those sessions first.

## Documentation

- [Command line](docs/cli.md): every command, and the `.dailies.toml` config
- [Requirements](docs/requirements/requirements.md) and [architecture](docs/requirements/architecture.md)
- [Glossary](GLOSSARY.md) of the terms Dailies uses
- [Decision records](docs/adr/)

## Contributing

Contributions are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) covers building, the checks CI runs, branches and commits. Everyone taking part follows the [Code of Conduct](CODE_OF_CONDUCT.md).

To report a vulnerability, follow the [security policy](SECURITY.md) rather than opening a public issue.

## Built with

Dailies is developed with [Claude Code](https://claude.com/claude-code), guided by these agent skills. Thanks to their authors:

- [Matt Pocock's skills](https://github.com/mattpocock/skills): grilling designs, domain modeling, TDD, code review, PR bodies and bug diagnosis.
- [rust-skills](https://github.com/leonardomso/rust-skills) by leonardomso: the Rust guidelines, trimmed for this project in [`.ai/skills/rust-skills`](.ai/skills/rust-skills/SKILL.md).
- [SwiftUI-Agent-Skill](https://github.com/AvdLee/SwiftUI-Agent-Skill) by AvdLee: the SwiftUI guidelines, trimmed in [`.ai/skills/swiftui-skills`](.ai/skills/swiftui-skills/SKILL.md).
- [commit-atomic](https://github.com/jellydn/my-ai-tools) from jellydn's my-ai-tools: atomic conventional commits, adapted in [`.ai/skills/commit-atomic`](.ai/skills/commit-atomic/SKILL.md).

The rules agents follow in this repository are in [`.ai/rules`](.ai/rules/index.md).

## License

[MIT](LICENSE)
