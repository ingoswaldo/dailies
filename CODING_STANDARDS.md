# Coding standards

Read during review. `scripts/check` already enforces formatting, clippy lints and the tests, including the `dailies-domain` purity guards, so a review spends its attention on what no tool checks.

## Where the rules live

- **Rust**: `.ai/skills/rust-skills/SKILL.md` indexes 93 rules by category, with a table mapping each kind of change to its categories. Read the rule files for the categories the diff touches.
- **Swift and SwiftUI** (`apps/macos`): `.ai/skills/swiftui-skills/SKILL.md` gives the Dailies context and operating rules, and points to the reference files for each topic. Read the references for the areas the diff touches; file placement and target imports follow `.ai/rules/macos-structure.md`.
- **Commits**: `.ai/skills/commit-atomic/SKILL.md`.
- **Branches and PRs**: `.ai/rules/git-flow.md`.
- **Domain names and design decisions**: `GLOSSARY.md` and `docs/adr/`, as `.ai/rules/domain.md` describes.

## Rules

### A behaviour fix comes with a regression test

A change that fixes behaviour (a `fix` commit, or a fix made after a review) adds a test that fails without the fix. When the code has no test seam yet, the fix creates one: a binary's behaviour is tested by running it, as `crates/dailies-cli/tests/logging.rs` does.
