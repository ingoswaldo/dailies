# Dailies

Dailies turns every coding-agent session into a running copy of a full-stack web app, which you open in your own browser, judge, and keep or cut.

It is in early development: the first milestone (M0) is a `dailies` command line built from source. See the [requirements](docs/requirements/requirements.md), the [architecture](docs/requirements/architecture.md), the [glossary](GLOSSARY.md) and the [decision records](docs/adr/).

## Build from source

Install Rust with [rustup](https://rustup.rs). Dailies needs Rust 1.96 or later.

```bash
git clone https://github.com/ingoswaldo/dailies.git
cd dailies
cargo build
cargo run -p dailies-cli -- --version
```

The binary is `target/debug/dailies`. Before opening a pull request, run the checks CI runs: formatting, clippy with warnings as errors, and the tests.

```bash
scripts/check
```

`scripts/check clippy test` runs only the checks you name. CI also builds on Rust 1.96; that check runs only in CI.
