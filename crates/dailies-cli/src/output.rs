//! Writing command output. Results go to stdout; prompts and notes go to stderr, so a
//! script reading stdout gets only results.

use std::io::{self, Write};

/// Writes `text` and a newline to stdout.
pub(crate) fn line(text: &str) -> io::Result<()> {
    writeln!(io::stdout().lock(), "{text}")
}

/// Writes `text` and a newline to stderr.
pub(crate) fn note(text: &str) -> io::Result<()> {
    writeln!(io::stderr().lock(), "{text}")
}

/// Shows `question` on stderr and reads one line from stdin. Only `y` or `yes`, in any
/// case, counts as yes; so does nothing else, including the end of input.
pub(crate) fn confirm(question: &str) -> io::Result<bool> {
    let mut stderr = io::stderr().lock();
    write!(stderr, "{question} [y/N] ")?;
    stderr.flush()?;
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    let answer = answer.trim();
    Ok(answer.eq_ignore_ascii_case("y") || answer.eq_ignore_ascii_case("yes"))
}

/// `header` and `rows` as lines of left-aligned columns two spaces apart, the header first.
pub(crate) fn table<const N: usize>(header: [&str; N], rows: &[[String; N]]) -> Vec<String> {
    let header = header.map(str::to_owned);
    let widths: Vec<usize> = (0..N)
        .map(|column| {
            rows.iter()
                .chain([&header])
                .map(|row| row[column].len())
                .max()
                .unwrap_or_default()
        })
        .collect();
    [&header]
        .into_iter()
        .chain(rows)
        .map(|row| {
            row.iter()
                .zip(&widths)
                .map(|(cell, width)| format!("{cell:<width$}"))
                .collect::<Vec<_>>()
                .join("  ")
                .trim_end()
                .to_owned()
        })
        .collect()
}

/// `path`, with the user's home folder written `~`.
pub(crate) fn shown_path(path: &std::path::Path) -> String {
    if let Some(home) = std::env::home_dir()
        && let Ok(inside) = path.strip_prefix(&home)
    {
        return format!("~/{}", inside.display());
    }
    path.display().to_string()
}
