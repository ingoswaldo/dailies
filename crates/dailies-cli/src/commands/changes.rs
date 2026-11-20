//! `dailies changes …` (RV-1, RV-2): a session's uncommitted changes or branch changes as
//! the Changes tab shows them, one file's diff, and staging, discarding and committing; and
//! `dailies push` (RV-8).

use anyhow::bail;
use dailies_core::view_models::{
    ChangedFileView, ChangesKindView, ChangesView, DiffLineKind, DiffView,
};

use crate::output;

/// The view `--branch` picks.
fn view(branch: bool) -> ChangesKindView {
    if branch {
        ChangesKindView::Branch
    } else {
        ChangesKindView::Uncommitted
    }
}

/// `dailies changes list <project>/<slug> [--branch]`.
pub(crate) fn list(reference: &str, branch: bool) -> anyhow::Result<()> {
    let view = super::client()?.changes(reference, view(branch))?;
    for line in render(&view) {
        output::line(&line)?;
    }
    Ok(())
}

/// `dailies changes diff <project>/<slug> <file> [--branch]`.
pub(crate) fn diff(reference: &str, file: &str, branch: bool) -> anyhow::Result<()> {
    let diff = super::client()?.file_diff(reference, view(branch), file)?;
    for line in unified(&diff) {
        output::line(&line)?;
    }
    if diff.truncated {
        output::note("The diff has more than 10,000 lines; only the first ones are shown.")?;
    }
    Ok(())
}

/// `dailies changes stage <project>/<slug> (<file>... | --all)`.
pub(crate) fn stage(reference: &str, files: &[String], all: bool) -> anyhow::Result<()> {
    super::client()?.stage(reference, chosen(files, all)?)?;
    output::line(&format!("Staged {} in {reference}", what(files)))?;
    Ok(())
}

/// `dailies changes unstage <project>/<slug> (<file>... | --all)`.
pub(crate) fn unstage(reference: &str, files: &[String], all: bool) -> anyhow::Result<()> {
    super::client()?.unstage(reference, chosen(files, all)?)?;
    output::line(&format!("Unstaged {} in {reference}", what(files)))?;
    Ok(())
}

/// `dailies changes discard <project>/<slug> <file>... [--yes]`: lists what it discards and
/// asks first, unless `yes`.
pub(crate) fn discard(reference: &str, files: &[String], yes: bool) -> anyhow::Result<()> {
    let client = super::client()?;
    if !yes {
        let view = client.changes(reference, ChangesKindView::Uncommitted)?;
        let mut listed = vec![format!("Discarding in {reference} can't be undone:")];
        for file in files {
            let line = view
                .files
                .iter()
                .find(|listed| listed.path == *file)
                .and_then(|listed| listed.discard.clone())
                .unwrap_or_else(|| file.clone());
            listed.push(format!("  {line}"));
        }
        output::note(&listed.join("\n"))?;
        if !output::confirm("Discard them?")? {
            bail!("did not discard anything in {reference}");
        }
    }
    client.discard(reference, files)?;
    output::line(&format!("Discarded {} in {reference}", what(files)))?;
    Ok(())
}

/// `dailies changes commit <project>/<slug> --message <text>`.
pub(crate) fn commit(reference: &str, message: &str) -> anyhow::Result<()> {
    let committed = super::client()?.commit(reference, message)?;
    output::line(&format!(
        "Committed {} in {}",
        committed.commit, committed.session
    ))?;
    Ok(())
}

/// `dailies push <project>/<slug>`: what went where, and the upstream it set.
pub(crate) fn push(reference: &str) -> anyhow::Result<()> {
    let pushed = super::client()?.push(reference)?;
    let to = format!("{}/{}", pushed.remote, pushed.remote_branch);
    let commits = match pushed.commits {
        0 => String::new(),
        1 => "1 commit of ".to_owned(),
        count => format!("{count} commits of "),
    };
    output::line(&format!("Pushed {commits}{} to {to}", pushed.branch))?;
    if pushed.set_upstream {
        output::line(&format!("{} now tracks {to}", pushed.branch))?;
    }
    Ok(())
}

/// The files to act on: `files`, or every one with `--all`, which clap keeps apart.
fn chosen(files: &[String], all: bool) -> anyhow::Result<Option<&[String]>> {
    match (all, files.is_empty()) {
        (true, _) => Ok(None),
        (false, false) => Ok(Some(files)),
        (false, true) => bail!("name the files, or --all"),
    }
}

/// `README.md`, `2 files`, or `every file` for `--all`.
fn what(files: &[String]) -> String {
    match files {
        [] => "every file".to_owned(),
        [file] => file.clone(),
        files => format!("{} files", files.len()),
    }
}

/// The lines `changes list` prints: each file, then the totals, then, for branch changes,
/// the commits on the branch.
fn render(view: &ChangesView) -> Vec<String> {
    if let Some(problem) = &view.problem {
        return vec![problem.clone()];
    }
    let mut lines: Vec<String> = view.files.iter().map(file_line).collect();
    let files = match view.files.len() {
        1 => "1 file".to_owned(),
        count => format!("{count} files"),
    };
    let scope = match (&view.view, &view.base_branch) {
        (ChangesKindView::Branch, Some(base)) => format!("on this branch, against {base}"),
        _ => "uncommitted".to_owned(),
    };
    if !lines.is_empty() {
        lines.push(String::new());
    }
    lines.push(format!(
        "{files}, +{} -{} {scope}",
        view.added, view.removed
    ));
    if view.view == ChangesKindView::Branch {
        lines.push(String::new());
        lines.push(format!("Commits on this branch: {}", view.commits.len()));
        for commit in &view.commits {
            lines.push(format!(
                "  {}  {}  ({})",
                commit.id, commit.subject, commit.author
            ));
        }
    }
    lines
}

/// One file: its kind, its staging state in the uncommitted view, its path, and its counts.
fn file_line(file: &ChangedFileView) -> String {
    let staging = file
        .staging
        .map(|staging| format!("{:<13}  ", staging.as_str()))
        .unwrap_or_default();
    let path = match &file.old_path {
        Some(old) => format!("{} (from {old})", file.path),
        None => file.path.clone(),
    };
    let counts = match (file.added, file.removed) {
        (Some(added), Some(removed)) => format!("+{added} -{removed}"),
        _ => "binary".to_owned(),
    };
    format!("{}  {staging}{path}  {counts}", file.kind.letter())
}

/// The diff as `git diff` prints it, without its index line.
fn unified(diff: &DiffView) -> Vec<String> {
    let old = diff.file.old_path.as_deref().unwrap_or(&diff.file.path);
    let mut lines = vec![format!("--- a/{old}"), format!("+++ b/{}", diff.file.path)];
    if diff.binary {
        lines.push("Binary file".to_owned());
        return lines;
    }
    for hunk in &diff.hunks {
        lines.push(hunk.header.clone());
        for line in &hunk.lines {
            let mark = match line.kind {
                DiffLineKind::Context => ' ',
                DiffLineKind::Added => '+',
                DiffLineKind::Removed => '-',
            };
            lines.push(format!("{mark}{}", line.text));
            if line.no_newline {
                lines.push("\\ No newline at end of file".to_owned());
            }
        }
    }
    lines
}
