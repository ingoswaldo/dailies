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
