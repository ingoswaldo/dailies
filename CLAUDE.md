# Dailies

Desktop app where every coding-agent session gets its own running full-stack
environment. Requirements: `docs/requirements/requirements.md`.
Architecture: `docs/requirements/architecture.md`.

## Agent skills

### Issue tracker

Issues and specs are GitHub issues in `ingoswaldo/dailies`, managed with the `gh` CLI. See `docs/agents/issue-tracker.md`.

### Triage labels

Default vocabulary: `needs-triage`, `needs-info`, `ready-for-agent`, `ready-for-human`, `wontfix`. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: one `GLOSSARY.md` and `docs/adr/` at the repo root. See `docs/agents/domain.md`.
