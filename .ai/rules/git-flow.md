# Git Flow

Classic Git Flow, with every merge going through a pull request. Why: [ADR-0009](../../docs/adr/0009-git-flow-with-merge-commits.md).

## Branches

| Branch | Holds | From | Merges into |
|---|---|---|---|
| `main` | Released versions only, each tagged `vX.Y.Z` | | |
| `develop` | Finished work waiting for the next release; the default branch | | |
| `feature/<issue>-<slug>` | Any planned change: code, docs, chores | `develop` | `develop` |
| `bugfix/<issue>-<slug>` | A fix for something already on `develop` | `develop` | `develop` |
| `release/vX.Y.Z` | Preparing a release | `develop` | `main`, then back into `develop` |
| `hotfix/vX.Y.Z` | An urgent fix to a released version | `main` | `main`, then back into `develop` |

`<issue>` is the GitHub issue number; when there is no issue, drop it and its dash (`feature/ai-rules`). `<slug>` is short kebab-case.

## Who does what

You create the branch, commit (`commit-atomic` skill), push, and open the PR. The maintainer merges PRs. Once they merge a release or hotfix PR, you push its tag, which publishes the release.

- Commit only on `feature/`, `bugfix/`, `release/` and `hotfix/` branches. GitHub can't protect branches on this repo, so this rule is the only guard for `main` and `develop`.
- Leave every PR for the maintainer to merge; `gh pr merge` is theirs. Run `git tag` only for a release or hotfix PR they have merged. Never run `gh release create` or upload release assets yourself.
- Create `release/` and `hotfix/` branches only when asked.
- Use plain `git` and `gh`. The `git flow` CLI's `finish` merges and tags locally, skipping the PR.

## Starting work

```bash
git switch develop && git pull --ff-only
git switch -c feature/<issue>-<slug>
```

## Opening a PR

```bash
git push -u origin HEAD
gh pr create --base develop --title "<type>(<scope>): <subject>" --body-file <file> --assignee @me
```

- **Base**: `develop` for `feature/` and `bugfix/`; `main` for `release/` and `hotfix/`.
- **Title**: one conventional-commit line for the whole branch, with the same types as `commit-atomic`.
- **Body**: written with the `mattpocock-skills:pr` skill, plus `Closes #<issue>` when there is an issue.
- **Assignee**: the PR's creator, through `--assignee @me`: `gh` puts the account it is logged in as, the one opening the PR, in place of `@me`.
- **Attribution**: the title and body read as the author's own, with no AI co-author lines, "Generated with Claude Code" footers, or similar text.

PRs merge as merge commits, so each atomic commit survives. Squash and rebase merging are off on GitHub, and merged branches are deleted automatically.

## Release (only when asked)

1. `git switch -c release/vX.Y.Z develop`, then commit the version bump and any release-only fixes there.
2. Open a PR from `release/vX.Y.Z` into `main`.
3. Once the maintainer merges it, tag `main` and push the tag. The push runs the release workflow (`.github/workflows/release.yml`, [ADR-0018](../../docs/adr/0018-free-releases-without-the-apple-developer-program.md)), which builds, signs and publishes the GitHub release with generated notes, then updates the Homebrew tap. Watch it and report how it ended:

   ```bash
   git fetch origin && git tag vX.Y.Z origin/main && git push origin vX.Y.Z
   gh run watch "$(gh run list --workflow release.yml --branch vX.Y.Z --limit 1 --json databaseId --jq '.[0].databaseId')" --exit-status
   ```

   If it fails, report why, from `gh run view --log-failed`. Never publish a release by hand: fix the cause on a branch, or ask the maintainer to rerun the workflow. A rerun (`gh run rerun <run-id> --failed`) works while the release isn't published, or when only the tap step failed. A published release is immutable and its tag can't be moved, so fixing one takes a new version.
4. Back-merge: point the release branch at `main` and open a PR from it into `develop`:

   ```bash
   git fetch origin && git switch -C release/vX.Y.Z origin/main
   git push -u origin HEAD
   gh pr create --base develop --title "chore(release): merge vX.Y.Z back into develop"
   ```

   Never open a PR with `main` itself as the head branch: GitHub's automatic branch deletion would delete `main` after the merge.

## Hotfix (only when asked)

Same steps as a release, including pushing the tag and watching the release workflow, but branch from `main`: `git switch -c hotfix/vX.Y.Z main`.

## Versions

Tags are `vX.Y.Z` (Semantic Versioning). Versions stay at `0.x` until the M1 macOS MVP ships as `v1.0.0`. Release notes are GitHub's generated notes; there is no `CHANGELOG.md`.
