# CI runs only the jobs a change can affect

CI is one workflow whose first job reads which paths a change touches, and each other job runs only when the change can affect it: Rust Check (Linux and macOS) and MSRV for changes to the Rust workspace, the macOS app job for changes to the app, its build scripts, or any crate the app links (all but `dailies-cli`), every job when the workflow itself changes or when it is started by hand, and none for docs. CI runs on pull requests and on pushes to `main`, not on pushes to `develop`. A reader might expect every job on every change; we chose this because macOS runners cost about ten times as much as Linux ones, the repo is private, so its Actions minutes are billed, and most changes touch only one side of the app.

## Considered Options

- **Every job on every change.** Rejected: a docs or Swift-only change paid for two macOS Rust builds it could not break.
- **Separate workflows with `paths:` filters.** Rejected: a workflow that doesn't run reports no status, so once the repo can use branch protection, a required check would stay pending and block the merge. A skipped job inside a workflow that runs counts as passed.
- **Also run on pushes to `develop`.** Rejected: the pull request run already tests the branch merged into `develop`. Only two pull requests that pass apart and break together slip through, which is rare with one maintainer; a manual run covers it.

## Consequences

- The path filters must follow the crate graph: if the app starts linking `dailies-cli`, or a new path feeds a job, the filter in `.github/workflows/ci.yml` changes too.
- `cargo fmt --check` runs on the Linux runner only, as formatting doesn't depend on the OS.
- A breakage that only shows when two pull requests meet on `develop` is caught by the next pull request's run, the release pull request into `main`, or a manual run.
- The Release workflow's dry run (ADR-0018) follows the same rule on pull requests into `develop`: a job runs only when the change touches the files it packages or checks. Pull requests into `main` run every job, as the tag push after them builds what they merge.
- The repository has since gone public (ADR-0018), so standard runners' minutes are no longer billed. The filters still save wall-clock time and the few macOS runners an account can use at once.
