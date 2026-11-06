//! A worktree session's env file, such as `.env` (EN-4, ADR-0005): the file Dailies
//! rewrites with the session's values.

use std::borrow::{Borrow, Cow};
use std::collections::{BTreeMap, BTreeSet};
use std::error::Error;
use std::fmt;
use std::ops::Range;
use std::str::FromStr;

use serde::Deserialize;

/// The name of a variable in an env file, such as `APP_URL`: letters, digits and `_`, not
/// starting with a digit, as shells and dotenv libraries all accept.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Deserialize)]
#[serde(try_from = "String")]
pub struct EnvKey(String);

impl EnvKey {
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for EnvKey {
    type Err = EnvKeyError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let starts_well = text
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphabetic() || c == '_');
        let rest_ok = text.chars().all(|c| c.is_ascii_alphanumeric() || c == '_');
        if starts_well && rest_ok {
            Ok(Self(text.to_owned()))
        } else {
            Err(EnvKeyError(text.to_owned()))
        }
    }
}

impl TryFrom<String> for EnvKey {
    type Error = EnvKeyError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

/// Lets a map of keys be looked up by a plain string.
impl Borrow<str> for EnvKey {
    fn borrow(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for EnvKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A key that [`EnvKey`] rejects.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvKeyError(String);

impl fmt::Display for EnvKeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "`{}` is not a valid env variable name: use letters, digits and `_`, not \
             starting with a digit, such as `APP_URL`",
            self.0
        )
    }
}

impl Error for EnvKeyError {}

/// `text`, an env file, with each of `values` set: a key the file has gets its new value
/// where it is, on every line that sets it, and the others are added at the end in order.
/// Every other byte stays as it was (comments, order, blank lines, the comment after a
/// value), so rewriting the result again gives the same text. Each value is written so that
/// phpdotenv, which Laravel reads `.env` with, reads back exactly that value.
pub fn rewrite(text: &str, values: &BTreeMap<EnvKey, String>) -> String {
    let mut rewritten = String::with_capacity(text.len());
    let mut copied = 0;
    let mut replaced = BTreeSet::new();
    for Assignment { key, value } in assignments(text) {
        if let Some(new) = values.get(key) {
            rewritten.push_str(&text[copied..value.start]);
            rewritten.push_str(&quoted(new));
            copied = value.end;
            replaced.insert(key);
        }
    }
    rewritten.push_str(&text[copied..]);

    // Added lines end as the file's first line does.
    let newline = match text.find('\n') {
        Some(at) if text[..at].ends_with('\r') => "\r\n",
        _ => "\n",
    };
    for (key, value) in values {
        if replaced.contains(key.as_str()) {
            continue;
        }
        if !rewritten.is_empty() && !rewritten.ends_with('\n') {
            rewritten.push_str(newline);
        }
        rewritten.push_str(key.as_str());
        rewritten.push('=');
        rewritten.push_str(&quoted(value));
        rewritten.push_str(newline);
    }
    rewritten
}

/// The value `text`, an env file, gives `key`: what the last line that sets it says, as
/// phpdotenv reads it. `None` when no line sets it.
pub fn value(text: &str, key: &str) -> Option<String> {
    assignments(text)
        .into_iter()
        .rfind(|assignment| assignment.key == key)
        .map(|Assignment { value, .. }| unquoted(&text[value]))
}

/// A value's text as phpdotenv reads it: in single quotes as written, in double quotes with
/// its `\` escapes undone, and bare as it is. Text after a closing quote, which phpdotenv
/// refuses, is left out.
fn unquoted(text: &str) -> String {
    let Some(quote) = text.chars().next().filter(|c| matches!(c, '\'' | '"')) else {
        return text.to_owned();
    };
    let inside = &text[1..closing_quote(text, 1, quote).unwrap_or(text.len())];
    if quote == '\'' {
        return inside.to_owned();
    }
    let mut read = String::with_capacity(inside.len());
    let mut chars = inside.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            read.push(c);
            continue;
        }
        match chars.next() {
            Some('n') => read.push('\n'),
            Some('r') => read.push('\r'),
            Some('t') => read.push('\t'),
            Some('f') => read.push('\u{c}'),
            Some('v') => read.push('\u{b}'),
            Some(escaped @ ('"' | '\\' | '$')) => read.push(escaped),
            // phpdotenv refuses any other escape; keep it as written.
            Some(other) => {
                read.push('\\');
                read.push(other);
            }
            None => read.push('\\'),
        }
    }
    read
}

/// `value` as an env file writes it, so that phpdotenv reads back exactly `value`: bare when
/// it can be; in single quotes, which it reads as written, when it holds blanks, `#`, `$`,
/// `\`, `'` or a backtick; in double quotes with `\` escapes when it holds a single quote or
/// a line break, which single quotes can't keep on one line, or a double quote, as
/// phpdotenv takes a line with `="` and one unescaped `"` for the start of a value over
/// several lines.
fn quoted(value: &str) -> Cow<'_, str> {
    let is_bare = value
        .chars()
        .all(|c| !c.is_whitespace() && !c.is_control() && !"#\"'`$\\".contains(c));
    if is_bare {
        return Cow::Borrowed(value);
    }
    if !value.contains(['\'', '"', '\n', '\r']) {
        return Cow::Owned(format!("'{value}'"));
    }
    let mut quoted = String::with_capacity(value.len() + 2);
    quoted.push('"');
    for c in value.chars() {
        match c {
            '\\' => quoted.push_str("\\\\"),
            '"' => quoted.push_str("\\\""),
            '$' => quoted.push_str("\\$"),
            '\n' => quoted.push_str("\\n"),
            '\r' => quoted.push_str("\\r"),
            c => quoted.push(c),
        }
    }
    quoted.push('"');
    Cow::Owned(quoted)
}

/// One `KEY=value` in an env file: the key, and where its value is in the file's text.
#[derive(Debug, PartialEq, Eq)]
struct Assignment<'a> {
    key: &'a str,
    value: Range<usize>,
}

/// The blanks a line may have around its key, its `=` and its value.
const BLANKS: [char; 2] = [' ', '\t'];

/// The assignments in `text`, in order, read as phpdotenv reads them. A line that isn't one,
/// such as a comment, is skipped. A quoted value may run over several lines, which are then
/// part of it and not lines of their own.
fn assignments(text: &str) -> Vec<Assignment<'_>> {
    let mut found = Vec::new();
    let mut start = 0;
    while start < text.len() {
        let assignment = assignment(text, start);
        let last = assignment.as_ref().map_or(start, |found| found.value.end);
        start = line_end(text, last) + 1;
        found.extend(assignment);
    }
    found
}

/// The assignment on the line that starts at `start`: blanks, an optional `export`, the
/// key, blanks, `=`, and the value.
fn assignment(text: &str, start: usize) -> Option<Assignment<'_>> {
    let end = line_end(text, start);
    let mut rest = text[start..end].trim_start_matches(BLANKS);
    if let Some(after) = rest.strip_prefix("export")
        && after.starts_with(BLANKS)
    {
        rest = after.trim_start_matches(BLANKS);
    }
    let key_end = rest
        .find(|c: char| c == '=' || c.is_whitespace())
        .unwrap_or(rest.len());
    let key = &rest[..key_end];
    if key.is_empty() || key.starts_with('#') {
        return None;
    }
    let value = rest[key_end..]
        .trim_start_matches(BLANKS)
        .strip_prefix('=')?;
    Some(Assignment {
        key,
        value: value_at(text, end - value.len()),
    })
}

/// Where the value that starts right after an `=` at `start` is, read as phpdotenv reads
/// it. A quoted value ends at its closing quote, which is on a later line only when the
/// quote is a `"` right after the `=`. An unquoted one ends where a comment (`#`) or its
/// line starts, without the blanks before it. Text after a closing quote, which phpdotenv
/// refuses, counts as part of the value, so a rewrite replaces it too. An empty value is
/// right after the `=`.
fn value_at(text: &str, start: usize) -> Range<usize> {
    let end = line_end(text, start);
    let from = end - text[start..end].trim_start_matches(BLANKS).len();
    let mut unquoted_from = from;
    if let Some(quote) = text[from..end]
        .chars()
        .next()
        .filter(|c| matches!(c, '\'' | '"'))
    {
        let spans_lines = quote == '"' && from == start;
        let searched = if spans_lines { text.len() } else { end };
        match closing_quote(&text[..searched], from + 1, quote) {
            Some(close) => unquoted_from = close + 1,
            // Never closed: phpdotenv refuses the file; take the rest of the line.
            None => return from..from + text[from..end].trim_end().len(),
        }
    }
    let unquoted = &text[unquoted_from..line_end(text, unquoted_from)];
    let before_comment = unquoted.split('#').next().unwrap_or_default();
    let value_end = unquoted_from + before_comment.trim_end().len();
    if value_end == from {
        start..start
    } else {
        from..value_end
    }
}

/// The position of the `quote` that closes a value whose text starts at `from`. In double
/// quotes, a `\` escapes the character after it.
fn closing_quote(text: &str, from: usize, quote: char) -> Option<usize> {
    let mut chars = text[from..].char_indices();
    while let Some((at, c)) = chars.next() {
        if c == quote {
            return Some(from + at);
        }
        if c == '\\' && quote == '"' {
            chars.next();
        }
    }
    None
}

/// The position of the `\n` that ends the line `at` is on, or the end of `text`.
fn line_end(text: &str, at: usize) -> usize {
    text[at..]
        .find('\n')
        .map_or(text.len(), |offset| at + offset)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn values(pairs: &[(&str, &str)]) -> BTreeMap<EnvKey, String> {
        pairs
            .iter()
            .map(|(key, value)| (key.parse().unwrap(), (*value).to_owned()))
            .collect()
    }

    #[test]
    fn a_value_is_read_as_the_last_line_that_sets_its_key_gives_it() {
        let text = "DB_CONNECTION=mysql\n# DB_DATABASE=old\nexport DB_DATABASE = shop # main\n\
                    DB_CONNECTION=sqlite\nDB_PASSWORD=\n";

        assert_eq!(value(text, "DB_CONNECTION").as_deref(), Some("sqlite"));
        assert_eq!(value(text, "DB_DATABASE").as_deref(), Some("shop"));
        assert_eq!(value(text, "DB_PASSWORD").as_deref(), Some(""));
        assert_eq!(value(text, "DB_HOST"), None);
    }

    #[test]
    fn a_quoted_value_is_read_without_its_quotes_and_with_its_escapes_undone() {
        let text = "A='Corner Shop' # name\nB=\"it's \\\"$5\\\" \\\\ off\"\nC='a\\nb'\n\
                    D=\"line 1\\nline 2\"\nE=\"\"\n";

        assert_eq!(value(text, "A").as_deref(), Some("Corner Shop"));
        assert_eq!(value(text, "B").as_deref(), Some("it's \"$5\" \\ off"));
        assert_eq!(value(text, "C").as_deref(), Some("a\\nb"));
        assert_eq!(value(text, "D").as_deref(), Some("line 1\nline 2"));
        assert_eq!(value(text, "E").as_deref(), Some(""));
    }

    #[test]
    fn a_key_the_file_has_gets_its_new_value_where_it_is() {
        let text = "APP_NAME=shop\nAPP_URL=http://localhost\n\n# Database\nDB_HOST=127.0.0.1\n";

        let rewritten = rewrite(
            text,
            &values(&[("APP_URL", "https://feat-x.shop.localhost")]),
        );

        assert_eq!(
            rewritten,
            "APP_NAME=shop\nAPP_URL=https://feat-x.shop.localhost\n\n# Database\nDB_HOST=127.0.0.1\n"
        );
    }

    #[test]
    fn keys_the_file_lacks_are_added_at_the_end_in_order() {
        let set = values(&[("SERVER_PORT", "20417"), ("APP_URL", "https://x.localhost")]);

        assert_eq!(
            rewrite("APP_NAME=shop\n", &set),
            "APP_NAME=shop\nAPP_URL=https://x.localhost\nSERVER_PORT=20417\n"
        );
        assert_eq!(
            rewrite("APP_NAME=shop", &set),
            "APP_NAME=shop\nAPP_URL=https://x.localhost\nSERVER_PORT=20417\n"
        );
        assert_eq!(
            rewrite("", &set),
            "APP_URL=https://x.localhost\nSERVER_PORT=20417\n"
        );
    }

    #[test]
    fn a_value_with_blanks_a_hash_or_a_dollar_is_single_quoted_to_be_read_as_it_is() {
        let set = values(&[
            ("APP_NAME", "Corner Shop"),
            ("DB_PASSWORD", "p@ss#1"),
            ("MAIL_FROM_NAME", "${APP_NAME}"),
            ("TABBED", "a\tb"),
        ]);

        assert_eq!(
            rewrite("", &set),
            "APP_NAME='Corner Shop'\nDB_PASSWORD='p@ss#1'\nMAIL_FROM_NAME='${APP_NAME}'\n\
             TABBED='a\tb'\n"
        );
    }

    #[test]
    fn a_value_with_a_single_quote_or_a_newline_is_double_quoted_with_escapes() {
        let set = values(&[
            ("GREETING", "it's \"$5\" \\ off"),
            ("KEY_PEM", "line 1\nline 2\r\n"),
        ]);

        assert_eq!(
            rewrite("", &set),
            "GREETING=\"it's \\\"\\$5\\\" \\\\ off\"\nKEY_PEM=\"line 1\\nline 2\\r\\n\"\n"
        );
    }

    #[test]
    fn a_plain_or_empty_value_is_written_without_quotes() {
        let set = values(&[
            ("APP_URL", "https://feat-x.shop.localhost:7443/a?b=c&d=%20"),
            ("MAIL_PASSWORD", ""),
        ]);

        assert_eq!(
            rewrite("", &set),
            "APP_URL=https://feat-x.shop.localhost:7443/a?b=c&d=%20\nMAIL_PASSWORD=\n"
        );
    }

    #[test]
    fn a_quoted_value_the_file_has_is_replaced_whole_and_the_comment_after_it_kept() {
        let text = "DB_PASSWORD=\"p@ss #1 word\" # from the vault\n\
                    GREETING=\"say \\\"hi\\\" # not a comment\"\n\
                    APP_NAME='Shop'\n";
        let set = values(&[
            ("DB_PASSWORD", "secret"),
            ("GREETING", "hello"),
            ("APP_NAME", "Corner Shop"),
        ]);

        assert_eq!(
            rewrite(text, &set),
            "DB_PASSWORD=secret # from the vault\nGREETING=hello\nAPP_NAME='Corner Shop'\n"
        );
    }

    #[test]
    fn the_layout_around_a_value_stays_as_it_was() {
        let text =
            "export APP_URL=http://localhost\n  APP_ENV = local  # here\nMAIL_HOST= # unset\n";
        let set = values(&[
            ("APP_URL", "https://x.localhost"),
            ("APP_ENV", "staging"),
            ("MAIL_HOST", "mailpit"),
        ]);

        assert_eq!(
            rewrite(text, &set),
            "export APP_URL=https://x.localhost\n  APP_ENV = staging  # here\nMAIL_HOST=mailpit # unset\n"
        );
    }

    #[test]
    fn a_quoted_value_over_several_lines_is_one_value() {
        let text = "JWT_KEY=\"-----BEGIN KEY-----\nAPP_URL=part of the key\n-----END KEY-----\"\n\
                    APP_URL=http://localhost\n";

        assert_eq!(
            rewrite(text, &values(&[("APP_URL", "https://x.localhost")])),
            "JWT_KEY=\"-----BEGIN KEY-----\nAPP_URL=part of the key\n-----END KEY-----\"\n\
             APP_URL=https://x.localhost\n"
        );
        assert_eq!(
            rewrite(text, &values(&[("JWT_KEY", "none")])),
            "JWT_KEY=none\nAPP_URL=http://localhost\n"
        );
    }

    #[test]
    fn comments_and_lines_that_set_no_key_are_left_as_they_are() {
        let text = "# APP_URL=http://old\nAPP_URL_PATH=/\nnot an assignment\nAPP_URL\n";

        assert_eq!(
            rewrite(text, &values(&[("APP_URL", "https://x.localhost")])),
            "# APP_URL=http://old\nAPP_URL_PATH=/\nnot an assignment\nAPP_URL\n\
             APP_URL=https://x.localhost\n"
        );
    }

    #[test]
    fn every_line_that_sets_a_key_gets_the_new_value() {
        let text = "APP_URL=http://one\nAPP_DEBUG=true\nAPP_URL=http://two\n";

        assert_eq!(
            rewrite(text, &values(&[("APP_URL", "https://x.localhost")])),
            "APP_URL=https://x.localhost\nAPP_DEBUG=true\nAPP_URL=https://x.localhost\n"
        );
    }

    #[test]
    fn a_file_with_windows_line_endings_keeps_them_for_the_keys_it_gets() {
        let text = "APP_URL=http://localhost\r\nAPP_ENV=local";

        assert_eq!(
            rewrite(
                text,
                &values(&[("APP_URL", "https://x.localhost"), ("SERVER_PORT", "1")])
            ),
            "APP_URL=https://x.localhost\r\nAPP_ENV=local\r\nSERVER_PORT=1\r\n"
        );
    }

    #[test]
    fn a_value_whose_quote_never_closes_is_replaced_to_the_end_of_its_line() {
        let text = "APP_URL=\"http://localhost\nAPP_ENV=local\n";

        assert_eq!(
            rewrite(text, &values(&[("APP_URL", "https://x.localhost")])),
            "APP_URL=https://x.localhost\nAPP_ENV=local\n"
        );
    }

    #[test]
    fn text_after_a_closing_quote_belongs_to_the_value_so_a_second_rewrite_changes_nothing() {
        let set = values(&[("APP_NAME", "shop")]);

        let once = rewrite("APP_NAME='Corner'Shop # name\n", &set);

        assert_eq!(once, "APP_NAME=shop # name\n");
        assert_eq!(rewrite(&once, &set), once);
    }

    #[test]
    fn rewriting_twice_gives_the_same_file_whatever_the_values_hold() {
        let set = values(&[
            ("A", "Corner Shop"),
            ("B", "it's \"$5\" \\ off"),
            ("C", "line 1\nline 2"),
            ("D", ""),
            ("E", "p@ss#1"),
            ("F", "plain"),
        ]);
        let once = rewrite("A=x # keep\nB=\"y\"\nexport C='z'\nD=w\n", &set);

        let twice = rewrite(&once, &set);

        assert_eq!(twice, once);
    }

    #[test]
    fn a_value_with_a_double_quote_is_double_quoted_so_phpdotenv_reads_it_on_one_line() {
        // phpdotenv takes a line holding `="` and one unescaped `"` as the start of a
        // value over several lines, so `A='x="y'` would make it refuse the whole file.
        let set = values(&[("A", "x=\"y"), ("B", "say \"hi\"")]);

        assert_eq!(rewrite("", &set), "A=\"x=\\\"y\"\nB=\"say \\\"hi\\\"\"\n");
    }

    #[test]
    fn only_a_double_quote_right_after_the_equals_opens_a_value_over_several_lines() {
        // phpdotenv refuses these files; the rewrite still mustn't swallow the lines after.
        let text = "A='abc\nB=1\nC='x'\nD = \"def\nE=2\nF=\"y\"\n";
        let set = values(&[("A", "a"), ("B", "b"), ("D", "d"), ("E", "e")]);

        assert_eq!(
            rewrite(text, &set),
            "A=a\nB=b\nC='x'\nD = d\nE=e\nF=\"y\"\n"
        );
    }
}
