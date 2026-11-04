//! Destructive actions (NF-6): Dailies removes only owned resources, and never the main
//! checkout's database.

use std::error::Error;
use std::fmt;

/// The databases a MySQL server keeps for itself.
const SYSTEM_DATABASES: [&str; 4] = ["mysql", "sys", "information_schema", "performance_schema"];

/// Whether Dailies may drop `owned`, a session database that an ownership record names, on
/// the server where `main` is the main checkout's database. The ownership record is what
/// allows it; this double-checks that the record can't name main's database, or one of the
/// server's own, whatever went wrong. Names are compared ignoring letter case, as servers
/// on macOS do.
pub fn may_drop_database(owned: &str, main: &str) -> Result<(), DropRefused> {
    if owned.eq_ignore_ascii_case(main) {
        return Err(DropRefused::MainDatabase(owned.to_owned()));
    }
    if SYSTEM_DATABASES
        .iter()
        .any(|system| owned.eq_ignore_ascii_case(system))
    {
        return Err(DropRefused::SystemDatabase(owned.to_owned()));
    }
    Ok(())
}

/// Why Dailies won't drop a database.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DropRefused {
    /// It is the main checkout's database.
    MainDatabase(String),
    /// It is one the server keeps for itself.
    SystemDatabase(String),
}

impl fmt::Display for DropRefused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MainDatabase(name) => write!(
                f,
                "the database {name} is the main checkout's, so Dailies doesn't drop it"
            ),
            Self::SystemDatabase(name) => write!(
                f,
                "the database {name} is the server's own, so Dailies doesn't drop it"
            ),
        }
    }
}

impl Error for DropRefused {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_session_database_whose_name_differs_from_mains_may_be_dropped() {
        assert_eq!(may_drop_database("vensure_feat_x", "vensure"), Ok(()));
    }

    #[test]
    fn the_main_checkouts_database_is_never_dropped_whatever_its_letter_case() {
        for owned in ["vensure", "VENSURE", "Vensure"] {
            assert_eq!(
                may_drop_database(owned, "vensure"),
                Err(DropRefused::MainDatabase(owned.to_owned())),
                "{owned}"
            );
        }
    }

    #[test]
    fn the_servers_own_databases_are_never_dropped() {
        for owned in ["mysql", "sys", "information_schema", "PERFORMANCE_SCHEMA"] {
            assert_eq!(
                may_drop_database(owned, "vensure"),
                Err(DropRefused::SystemDatabase(owned.to_owned())),
                "{owned}"
            );
        }
    }

    #[test]
    fn a_refusal_says_what_was_kept() {
        assert_eq!(
            may_drop_database("vensure", "vensure")
                .unwrap_err()
                .to_string(),
            "the database vensure is the main checkout's, so Dailies doesn't drop it"
        );
    }
}
