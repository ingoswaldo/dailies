# Dailies agent rules

Dailies is a desktop app where every coding-agent session gets its own running full-stack environment. Product scope: `docs/requirements/requirements.md`. Design: `docs/requirements/architecture.md`.

Change files only on a `feature/`, `bugfix/`, `release/` or `hotfix/` branch. `main` and `develop` change only through PRs the maintainer merges.

Each line below is a trigger and what you must use when it fires. Project skills live in `.ai/skills/` (Claude Code finds them through `.claude/skills`); `mattpocock-skills:*` skills come from a Claude Code plugin.

- **Branching, pushing, opening a PR, releasing**: `.ai/rules/git-flow.md`
- **Committing**: `commit-atomic` skill (`.ai/skills/commit-atomic/SKILL.md`)
- **Verifying a change**, before each commit and PR: `scripts/check`, the checks CI runs
- **Writing a PR body**: `mattpocock-skills:pr` skill
- **Writing, reviewing or refactoring Rust**: `rust-skills` skill (`.ai/skills/rust-skills/SKILL.md`)
- **Writing, reviewing or refactoring Swift or SwiftUI** (`apps/macos`): `swiftui-skills` skill (`.ai/skills/swiftui-skills/SKILL.md`)
- **Writing, reviewing or refactoring the Linux app** (`apps/linux`, gtk-rs, Blueprint): `gtk-rs-skills` skill (`.ai/skills/gtk-rs-skills/SKILL.md`)
- **Reviewing a branch or PR**: `mattpocock-skills:code-review` skill
- **Reading or writing a GitHub issue**: `.ai/rules/issue-tracker.md` (the `gh` commands for `ingoswaldo/dailies`). Triage labels: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix` (`.ai/rules/triage-labels.md`).
- **Domain terms and ADRs**: before naming a domain concept or changing an area an ADR covers, `.ai/rules/domain.md` (single context: `GLOSSARY.md` and `docs/adr/` at the root).
- **Adding, moving or splitting files, targets or dependencies in `apps/macos`**: `.ai/rules/macos-structure.md`
- **Adding, moving or splitting files, crates or dependencies in `apps/linux`**: `.ai/rules/linux-structure.md`
