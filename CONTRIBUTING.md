# Contributing to Dailies

Thanks for helping. Dailies is maintained by one person, so small, focused changes that start from an issue are the easiest to review and merge. By taking part you agree to the [Code of Conduct](CODE_OF_CONDUCT.md).

## Before you start

- **Bugs and ideas**: open an [issue](https://github.com/ingoswaldo/dailies/issues/new/choose) first, with the **Bug report** or **Feature request** form, so we can agree on the change before you write it. New issues get the `needs-triage` label; when triaging, the maintainer adds `macos`, `linux` or `cli` for the part of Dailies an issue affects, and `ready-for-human` or `ready-for-agent` once the issue is specified and ready to work on.
- **Vulnerabilities**: never in a public issue. Follow the [security policy](SECURITY.md).
- **Scope and design**: read the [requirements](docs/requirements/requirements.md) and the [architecture](docs/requirements/architecture.md). Use the terms in the [glossary](GLOSSARY.md), and check the [decision records](docs/adr/) before changing an area one covers.

## Build from source

You need Rust 1.96 or later ([rustup](https://rustup.rs)). The macOS app also needs macOS 14 or later and Xcode with its command-line tools. The Linux app needs GTK 4.14, libadwaita 1.5 and blueprint-compiler 0.12 or later; on Ubuntu 24.04, `sudo apt install libgtk-4-dev libadwaita-1-dev libvte-2.91-gtk4-dev blueprint-compiler`.

```bash
git clone https://github.com/ingoswaldo/dailies.git
cd dailies
cargo build                                  # the core and the dailies CLI
scripts/build-apple --debug                  # the core as an XCFramework, for the app
swift build --package-path apps/macos        # the macOS app
cargo run -p dailies-linux                   # the Linux app, on Linux
scripts/install-linux                        # or install it, with the CLI, in ~/.local/bin
```

All logic lives in the Rust core (`crates/`); the apps (`apps/macos`, `apps/linux`) only render what the core returns and forward actions. Where Swift code goes: [`.ai/rules/macos-structure.md`](.ai/rules/macos-structure.md); where the Linux app's code goes: [`.ai/rules/linux-structure.md`](.ai/rules/linux-structure.md).

## Run the checks

Before every commit and pull request, run the checks CI runs: formatting, clippy with warnings as errors, and the tests.

```bash
scripts/check
```

`scripts/check clippy test` runs only the checks you name. The Linux app's crates need GTK, so `clippy` and `test` leave them out and `scripts/check linux` lints and tests them; on Linux, `scripts/check` runs it too. The Linux app's widget tests lay out GTK widgets, so they run only with a display, as under `xvfb-run`, which CI uses; without one, they pass without running. CI also builds on Rust 1.96; that check runs only in CI. Some tests serve a page with PHP's built-in server, so they need `php` on your `PATH`. The MySQL session database tests run only when `DAILIES_TEST_MYSQL_URL` names an admin login on a MySQL server, as CI's MySQL 8.4 container does:

```bash
docker run --detach --name dailies-mysql --env MYSQL_ROOT_PASSWORD=password \
  --publish 127.0.0.1:33306:3306 mysql:8.4
DAILIES_TEST_MYSQL_URL=mysql://root:password@127.0.0.1:33306 scripts/check test
```

For the apps, CI also runs:

```bash
swift test --package-path apps/macos
scripts/smoke-macos-app                      # runs the app as the host on a temporary DAILIES_HOME
dbus-run-session -- xvfb-run -a scripts/smoke-linux-app   # the same for the Linux app, on Ubuntu
scripts/smoke-linux-install                  # runs scripts/install-linux into a temporary home
```

CI runs only the jobs a change can affect: Rust changes run the checks above, app changes run the app jobs, and docs-only changes run nothing ([ADR-0015](docs/adr/0015-ci-runs-only-the-jobs-a-change-can-affect.md)).

Coding standards are in [CODING_STANDARDS.md](CODING_STANDARDS.md).

## Branches and pull requests

Dailies uses Git Flow ([ADR-0009](docs/adr/0009-git-flow-with-merge-commits.md)). `develop` is the default branch; `main` holds released versions only.

1. Branch from `develop` as `feature/<issue>-<slug>` for a change, or `bugfix/<issue>-<slug>` for a fix to something already on `develop`.
2. Commit in small, atomic commits with [Conventional Commits](https://www.conventionalcommits.org) messages, such as `feat(macos): show a remove button on a project's card`.
3. Open the pull request against `develop`. Its title is one conventional-commit line for the whole branch; its body says what changed and why, with `Closes #<issue>`.

Pull requests merge as merge commits, so each commit stays in the history. The maintainer merges them.

Releases publish themselves when the maintainer pushes a `vX.Y.Z` tag: [docs/releasing.md](docs/releasing.md) covers the release workflow, its secrets and its one-time setup.

## Working with coding agents

Agents are welcome here. Claude Code, Codex and Gemini CLI read their instructions from [`CLAUDE.md`](CLAUDE.md), [`AGENTS.md`](AGENTS.md) and [`GEMINI.md`](GEMINI.md), which all point to [`.ai/rules`](.ai/rules/index.md): the branching, commit, verification and review rules, and the project skills in `.ai/skills`. You are responsible for every line you submit, whoever wrote it.

## License

Dailies is licensed under the [MIT License](LICENSE). By contributing, you agree that your contributions are licensed under it too.
