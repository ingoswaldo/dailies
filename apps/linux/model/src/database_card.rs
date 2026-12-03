//! The Environment tab's Database card (EN-3), as the macOS app's: the session database as
//! setup recorded it, its name, server and mode, what becomes of the main checkout's
//! database, and Copy connection URL when the session has a database of its own.

use std::path::Path;

use dailies_core::view_models::{DatabaseEngine, DatabaseModeView, DatabaseView};

use crate::home::tilde;
use crate::state::StateColour;

/// What the card shows for what setup didn't record.
const NOT_RECORDED: &str = "\u{2014}";

/// What the Database card shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseCard {
    /// `None` when the session's config gives it no database.
    pub details: Option<DatabaseDetails>,
    /// Instead of its details: why it has none.
    pub notice: Option<String>,
    /// Why the core gave no connection URL when last asked, until it is asked again.
    pub problem: Option<String>,
}

/// The session's database, as the card words it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseDetails {
    /// A MySQL database's name, or a SQLite file's name; `—` when setup didn't get as far
    /// as the database.
    pub name: String,
    /// The SQLite file's path, `~` for the home folder, when `name` shows only its name.
    pub name_tooltip: Option<String>,
    /// `MySQL · 127.0.0.1:3306`, or `SQLite · ~/code/shop/database/feat-cart.sqlite`.
    pub server: String,
    /// `Clone of shop, then php artisan migrate --force`.
    pub mode: String,
    /// What becomes of the main checkout's database; `None` when its mode wasn't recorded.
    pub main_checkout: Option<MainCheckoutDatabase>,
    /// Dailies created it, so cutting the session removes it: the card says so.
    pub is_owned: bool,
    /// Offers Copy connection URL: the session has a database of its own.
    pub can_copy_url: bool,
}

/// What becomes of the main checkout's database, in the colour that says whether it is
/// safe.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MainCheckoutDatabase {
    pub text: String,
    pub colour: StateColour,
}

impl DatabaseCard {
    /// The card of `database`, which the session's config may not give it, with `problem`,
    /// why the last connection URL asked for didn't come; paths under `home` start with `~`.
    pub(crate) fn of(database: Option<&DatabaseView>, problem: Option<&str>, home: &Path) -> Self {
        Self {
            details: database.map(|database| DatabaseDetails::of(database, home)),
            notice: database
                .is_none()
                .then(|| "No database: the config gives this session none.".to_owned()),
            problem: problem.map(str::to_owned),
        }
    }

    /// It offers Copy connection URL.
    pub fn can_copy_url(&self) -> bool {
        self.details
            .as_ref()
            .is_some_and(|details| details.can_copy_url)
    }
}

impl DatabaseDetails {
    fn of(database: &DatabaseView, home: &Path) -> Self {
        let is_sqlite = database.engine == Some(DatabaseEngine::Sqlite);
        let shown_path = |path: &str| {
            if is_sqlite {
                tilde(Path::new(path), home)
            } else {
                path.to_owned()
            }
        };
        let (name, name_tooltip) = match &database.name {
            Some(path) if is_sqlite => (
                Path::new(path)
                    .file_name()
                    .map_or_else(|| path.clone(), |name| name.to_string_lossy().into_owned()),
                Some(shown_path(path)),
            ),
            Some(name) => (name.clone(), None),
            None => (NOT_RECORDED.to_owned(), None),
        };
        let server = match (database.engine, &database.server) {
            (Some(DatabaseEngine::Mysql), Some(server)) => format!("MySQL \u{b7} {server}"),
            (Some(DatabaseEngine::Mysql), None) => "MySQL".to_owned(),
            (Some(DatabaseEngine::Sqlite), Some(file)) => {
                format!("SQLite \u{b7} {}", shown_path(file))
            }
            (Some(DatabaseEngine::Sqlite), None) => "SQLite".to_owned(),
            (None, Some(server)) => server.clone(),
            (None, None) => NOT_RECORDED.to_owned(),
        };
        let then_after = database
            .after
            .as_ref()
            .map(|after| format!(", then {after}"))
            .unwrap_or_default();
        let mode = match database.mode {
            Some(DatabaseModeView::Clone) => {
                let source = database
                    .source
                    .as_deref()
                    .map_or_else(|| "the main checkout's".to_owned(), shown_path);
                format!("Clone of {source}{then_after}")
            }
            Some(DatabaseModeView::Empty) => format!("Empty{then_after}"),
            Some(DatabaseModeView::Shared) => "Shared with the main checkout".to_owned(),
            None => NOT_RECORDED.to_owned(),
        };
        let main_checkout = database.mode.map(|mode| match mode {
            DatabaseModeView::Clone | DatabaseModeView::Empty => MainCheckoutDatabase {
                text: "Its database is never touched".to_owned(),
                colour: StateColour::Green,
            },
            DatabaseModeView::Shared => MainCheckoutDatabase {
                text: "This session uses its database: migrations here change it".to_owned(),
                colour: StateColour::Amber,
            },
        });
        Self {
            name,
            name_tooltip,
            server,
            mode,
            main_checkout,
            is_owned: database.is_owned,
            can_copy_url: database.has_connection_url,
        }
    }
}
