# Coding standards

Read during review. `scripts/check` already enforces formatting, clippy lints and the tests, including the `dailies-domain` purity guards, so a review spends its attention on what no tool checks.

## Where the rules live

- **Rust**: `.ai/skills/rust-skills/SKILL.md` indexes 93 rules by category, with a table mapping each kind of change to its categories. Read the rule files for the categories the diff touches.
- **Commits**: `.ai/skills/commit-atomic/SKILL.md`.
- **Branches and PRs**: `.ai/rules/git-flow.md`.
- **Domain names and design decisions**: `GLOSSARY.md` and `docs/adr/`, as `.ai/rules/domain.md` describes.

## Rules

### A behaviour fix comes with a regression test

A change that fixes behaviour (a `fix` commit, or a fix made after a review) adds a test that fails without the fix. When the code has no test seam yet, the fix creates one: a binary's behaviour is tested by running it, as `crates/dailies-cli/tests/logging.rs` does.
