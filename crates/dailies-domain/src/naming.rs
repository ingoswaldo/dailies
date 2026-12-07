//! Names Dailies derives from what the user typed: project names and session slugs (SE-11).

use std::error::Error;
use std::fmt;
use std::str::FromStr;

use crate::hash::stable_hash;

/// The longest slug, in characters (SE-11).
pub const MAX_SLUG_LEN: usize = 40;

/// The length of the `-xxxx` suffix that makes a cut or colliding slug unique.
const SUFFIX_LEN: usize = 5;

/// A project's name (PR-1): unique across projects, and part of every session URL of the
/// project.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ProjectName(String);

impl ProjectName {
    /// The name for a new project in a folder named `folder`. `is_taken` says whether another
    /// project already uses a name.
    pub fn for_folder(folder: &str, is_taken: impl Fn(&str) -> bool) -> Self {
        Self(unique_slug(folder, "project", is_taken))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for ProjectName {
    type Err = NameError;

    /// Parses a project name: one Dailies gave earlier, or one the user typed when adding a
    /// project. Either way it must already be a slug.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        check_slug(text, "project name").map(Self)
    }
}

impl fmt::Display for ProjectName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A session's slug (SE-11): fixed when the session is created, and used in its session URL,
/// its worktree folder and its session database name.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SessionSlug(String);

impl SessionSlug {
    /// The slug for a new session on `branch`. `is_taken` says whether another session of
    /// the project already uses a slug.
    pub fn for_branch(branch: &str, is_taken: impl Fn(&str) -> bool) -> Self {
        Self::for_name(branch, is_taken)
    }

    /// The slug for a new session named `name`, such as a single session's
    /// `Claude Code on main`: the same rules as [`for_branch`](Self::for_branch).
    pub fn for_name(name: &str, is_taken: impl Fn(&str) -> bool) -> Self {
        Self(unique_slug(name, "session", is_taken))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for SessionSlug {
    type Err = NameError;

    /// Parses a slug Dailies gave a session earlier.
    fn from_str(text: &str) -> Result<Self, Self::Err> {
        check_slug(text, "session slug").map(Self)
    }
}

impl fmt::Display for SessionSlug {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The longest database name MySQL takes, in characters.
pub const MAX_DATABASE_NAME_LEN: usize = 64;

/// The name of a session's database on a database server (SE-11): `<project>_<slug>`, with
/// each `-` as `_`, so it needs no quoting. One longer than [`MAX_DATABASE_NAME_LEN`] is cut
/// and ends in a `_xxxx` suffix derived from the whole name, so it stays unique.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionDatabaseName(String);

impl SessionDatabaseName {
    pub fn new(project: &ProjectName, slug: &SessionSlug) -> Self {
        let name = format!("{project}_{slug}").replace('-', "_");
        if name.len() <= MAX_DATABASE_NAME_LEN {
            return Self(name);
        }
        // Names are ASCII, so cutting at a byte index can't split a character.
        let stem = name[..MAX_DATABASE_NAME_LEN - SUFFIX_LEN].trim_end_matches('_');
        let suffix = format!("{:04x}", stable_hash(&[&name]) & 0xffff);
        Self(format!("{stem}_{suffix}"))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for SessionDatabaseName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// How the CLI names one session: `<project>/<slug>`.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionRef {
    pub project: ProjectName,
    pub slug: SessionSlug,
}

impl FromStr for SessionRef {
    type Err = NameError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let Some((project, slug)) = text.split_once('/') else {
            return Err(NameError::NotASessionRef(text.to_owned()));
        };
        Ok(Self {
            project: project.parse()?,
            slug: slug.parse()?,
        })
    }
}

impl fmt::Display for SessionRef {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.project, self.slug)
    }
}

/// A name that isn't one Dailies could have given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NameError {
    /// Not lowercase letters, digits and single inner dashes, or too long.
    NotASlug { text: String, what: &'static str },
    /// Not of the form `<project>/<slug>`.
    NotASessionRef(String),
}

impl fmt::Display for NameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotASlug { text, what } => write!(
                f,
                "`{text}` is not a valid {what}: use lowercase letters, digits and single \
                 dashes, at most {MAX_SLUG_LEN} characters"
            ),
            Self::NotASessionRef(text) => {
                write!(f, "`{text}` is not a session: write it as <project>/<slug>")
            }
        }
    }
}

impl Error for NameError {}

/// `text` if slugging would leave it as it is.
pub(crate) fn check_slug(text: &str, what: &'static str) -> Result<String, NameError> {
    if !text.is_empty() && text.len() <= MAX_SLUG_LEN && slugify(text) == text {
        Ok(text.to_owned())
    } else {
        Err(NameError::NotASlug {
            text: text.to_owned(),
            what,
        })
    }
}

/// The slug of `text`, at most [`MAX_SLUG_LEN`] characters and not taken. A slug that had to
/// be cut, was taken, or had nothing left (then it starts from `fallback`) gets a `-xxxx`
/// suffix derived from `text`, so the same `text` gets the same slug again.
pub(crate) fn unique_slug(text: &str, fallback: &str, is_taken: impl Fn(&str) -> bool) -> String {
    let slug = slugify(text);
    if !slug.is_empty() && slug.len() <= MAX_SLUG_LEN && !is_taken(&slug) {
        return slug;
    }

    let base = if slug.is_empty() { fallback } else { &slug };
    // Slugs are ASCII, so cutting at a byte index can't split a character.
    let stem = base[..base.len().min(MAX_SLUG_LEN - SUFFIX_LEN)].trim_end_matches('-');
    let mut attempt = 0_u64;
    loop {
        let candidate = format!("{stem}-{}", suffix(text, attempt));
        if !is_taken(&candidate) {
            return candidate;
        }
        attempt = attempt.wrapping_add(1);
    }
}

/// Four hex digits derived from `text` and `attempt`, the same every time.
fn suffix(text: &str, attempt: u64) -> String {
    let hash = if attempt == 0 {
        stable_hash(&[text])
    } else {
        stable_hash(&[text, &attempt.to_string()])
    };
    format!("{:04x}", hash & 0xffff)
}

/// Lowercases ASCII letters and turns each run of other characters into one `-`, with no
/// `-` at either end, so the result is a valid DNS label (when short enough).
fn slugify(text: &str) -> String {
    let mut slug = String::with_capacity(text.len());
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            slug.push(c.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    if slug.ends_with('-') {
        slug.pop();
    }
    slug
}

#[cfg(test)]
mod tests {
    use super::*;

    fn none_taken(_: &str) -> bool {
        false
    }

    #[test]
    fn a_session_slug_is_the_branch_lowercased_with_runs_of_other_characters_as_one_dash() {
        let slug = SessionSlug::for_branch("Feature//Add_Cart.v2", none_taken);

        assert_eq!(slug.as_str(), "feature-add-cart-v2");
    }

    #[test]
    fn a_session_slug_never_starts_or_ends_with_a_dash() {
        let slug = SessionSlug::for_branch("/fix/login bug!", none_taken);

        assert_eq!(slug.as_str(), "fix-login-bug");
    }

    /// `-xxxx`: a dash and four lowercase hex digits.
    fn has_suffix(slug: &str) -> bool {
        let Some((_, suffix)) = slug.rsplit_once('-') else {
            return false;
        };
        suffix.len() == 4
            && suffix
                .chars()
                .all(|c| c.is_ascii_digit() || ('a'..='f').contains(&c))
    }

    #[test]
    fn a_long_session_slug_is_cut_to_at_most_forty_characters_ending_in_a_suffix() {
        let branch = "feature/rewrite-the-whole-checkout-flow-for-guests-and-members";

        let slug = SessionSlug::for_branch(branch, none_taken);

        assert!(slug.as_str().len() <= MAX_SLUG_LEN, "{slug}");
        assert!(
            slug.as_str()
                .starts_with("feature-rewrite-the-whole-checkout"),
            "{slug}"
        );
        assert!(has_suffix(slug.as_str()), "{slug}");
    }

    #[test]
    fn long_branches_that_share_their_first_forty_characters_get_different_slugs() {
        let shared = "feature/rewrite-the-whole-checkout-flow-for-";

        let guests = SessionSlug::for_branch(&format!("{shared}guests"), none_taken);
        let members = SessionSlug::for_branch(&format!("{shared}members"), none_taken);

        assert_ne!(guests, members);
    }

    #[test]
    fn the_same_branch_always_gets_the_same_slug() {
        let branch = "feature/rewrite-the-whole-checkout-flow-for-guests-and-members";

        assert_eq!(
            SessionSlug::for_branch(branch, none_taken),
            SessionSlug::for_branch(branch, none_taken)
        );
    }

    #[test]
    fn a_slug_another_session_uses_gets_a_suffix() {
        let slug = SessionSlug::for_branch("feat/x", |slug| slug == "feat-x");

        assert!(slug.as_str().starts_with("feat-x-"), "{slug}");
        assert!(has_suffix(slug.as_str()), "{slug}");
    }

    #[test]
    fn a_slug_is_never_one_that_is_taken() {
        let first = SessionSlug::for_branch("feat/x", |slug| slug == "feat-x");
        let taken = ["feat-x".to_owned(), first.as_str().to_owned()];

        let second = SessionSlug::for_branch("feat/x", |slug| taken.iter().any(|t| t == slug));

        assert!(!taken.contains(&second.as_str().to_owned()), "{second}");
        assert!(has_suffix(second.as_str()), "{second}");
    }

    #[test]
    fn a_branch_without_letters_or_digits_still_gets_a_slug() {
        let slug = SessionSlug::for_branch("___", none_taken);

        assert!(slug.as_str().starts_with("session-"), "{slug}");
        assert!(has_suffix(slug.as_str()), "{slug}");
    }

    #[test]
    fn a_project_name_is_its_folder_name_slugged() {
        let name = ProjectName::for_folder("My Shop (2026)", none_taken);

        assert_eq!(name.as_str(), "my-shop-2026");
    }

    #[test]
    fn a_project_name_another_project_uses_gets_a_suffix() {
        let name = ProjectName::for_folder("shop", |name| name == "shop");

        assert!(name.as_str().starts_with("shop-"), "{name}");
        assert!(has_suffix(name.as_str()), "{name}");
    }

    #[test]
    fn a_session_reference_is_project_slash_slug() {
        let reference: SessionRef = "fixture/feat-x".parse().unwrap();

        assert_eq!(reference.project.as_str(), "fixture");
        assert_eq!(reference.slug.as_str(), "feat-x");
        assert_eq!(reference.to_string(), "fixture/feat-x");
    }

    #[test]
    fn names_that_slugging_would_change_are_not_valid_names() {
        for text in [
            "", "Fixture", "feat_x", "-feat", "feat-", "feat--x", "a/b", "é",
        ] {
            assert!(
                text.parse::<SessionSlug>().is_err(),
                "{text:?} parsed as a slug"
            );
            assert!(
                text.parse::<ProjectName>().is_err(),
                "{text:?} parsed as a name"
            );
        }
        assert!("a".repeat(MAX_SLUG_LEN + 1).parse::<SessionSlug>().is_err());
    }

    #[test]
    fn a_name_the_user_typed_is_a_project_name_when_it_is_already_a_slug() {
        for text in ["shop", "my-shop", "shop2", "a", &"a".repeat(MAX_SLUG_LEN)] {
            let name: ProjectName = text.parse().unwrap();
            assert_eq!(name.as_str(), text);
        }
        assert!("a".repeat(MAX_SLUG_LEN + 1).parse::<ProjectName>().is_err());
        assert!("My Shop".parse::<ProjectName>().is_err());
    }

    #[test]
    fn a_session_reference_needs_both_parts() {
        for text in ["fixture", "fixture/", "/feat-x", "fixture/feat-x/more"] {
            assert!(text.parse::<SessionRef>().is_err(), "{text:?} parsed");
        }
    }

    #[test]
    fn a_session_database_is_named_project_underscore_slug_with_dashes_as_underscores() {
        let name = SessionDatabaseName::new(
            &"my-shop".parse().unwrap(),
            &"feat-add-cart".parse().unwrap(),
        );

        assert_eq!(name.as_str(), "my_shop_feat_add_cart");
    }

    #[test]
    fn a_long_session_database_name_is_cut_to_mysqls_limit_and_stays_unique() {
        let project: ProjectName = "a-very-long-project-name-for-the-company".parse().unwrap();
        let slug = |text: &str| -> SessionSlug { text.parse().unwrap() };
        let guests = slug("feature-rewrite-the-whole-checkout-guest");
        let members = slug("feature-rewrite-the-whole-checkout-users");

        let name = SessionDatabaseName::new(&project, &guests);

        assert_eq!(name.as_str().len(), MAX_DATABASE_NAME_LEN, "{name}");
        assert!(name.as_str().starts_with("a_very_long_project"), "{name}");
        assert!(!name.as_str().contains('-'), "{name}");
        assert_eq!(name, SessionDatabaseName::new(&project, &guests));
        assert_ne!(name, SessionDatabaseName::new(&project, &members));
    }

    #[test]
    fn a_slug_cut_at_a_dash_does_not_end_up_with_two_dashes() {
        // Cutting at 35 characters lands right after the `-` that follows "abcd…".
        let branch = format!("{}-{}", "a".repeat(34), "b".repeat(20));

        let slug = SessionSlug::for_branch(&branch, none_taken);

        assert!(!slug.as_str().contains("--"), "{slug}");
        assert!(slug.as_str().len() <= 40, "{slug}");
    }

    #[test]
    fn a_single_session_slug_is_its_name_slugged() {
        let slug = SessionSlug::for_name("Claude Code on main", none_taken);

        assert_eq!(slug.as_str(), "claude-code-on-main");
    }

    #[test]
    fn a_single_session_name_another_session_uses_gets_a_suffix() {
        let slug =
            SessionSlug::for_name("Claude Code on main", |slug| slug == "claude-code-on-main");

        assert!(slug.as_str().starts_with("claude-code-on-main-"), "{slug}");
        assert!(has_suffix(slug.as_str()), "{slug}");
    }
}
