//! The Environment tab's Env values card (EN-4), as the macOS app's: each key Dailies wrote
//! to the session's env file, with the value the file holds now and the main checkout's
//! under it.

use dailies_core::view_models::{EnvValueView, EnvValuesView};

/// What the card shows for a value the env file doesn't hold.
const NONE: &str = "\u{2014}";

/// What the Env values card shows.
#[derive(Clone, PartialEq, Eq)]
pub struct EnvValuesCard {
    /// `.env — rewritten for this session`, or `Env file` when Dailies wrote none.
    pub title: String,
    /// Each key Dailies wrote, in order.
    pub rows: Vec<EnvValueRow>,
    /// Instead of rows: that Dailies wrote none.
    pub notice: Option<String>,
}

/// One env value Dailies wrote, as the card words it.
#[derive(Clone, PartialEq, Eq)]
pub struct EnvValueRow {
    pub key: String,
    /// What the worktree's env file holds now; `—` once the key is gone from it.
    pub session: String,
    /// `main checkout: <value>`, or `main checkout: —` when it has none.
    pub main_checkout: String,
}

impl EnvValuesCard {
    /// The card of `env`, the env values Dailies wrote; `None` when it wrote none.
    pub(crate) fn of(env: Option<&EnvValuesView>) -> Self {
        let rows: Vec<EnvValueRow> = env
            .map(|env| env.values.iter().map(EnvValueRow::of).collect())
            .unwrap_or_default();
        Self {
            title: env.map_or_else(
                || "Env file".to_owned(),
                |env| format!("{} \u{2014} rewritten for this session", env.file),
            ),
            notice: rows
                .is_empty()
                .then(|| "Dailies wrote no env values for this session.".to_owned()),
            rows,
        }
    }
}

impl EnvValueRow {
    fn of(value: &EnvValueView) -> Self {
        Self {
            key: value.key.clone(),
            session: value.session.clone().unwrap_or_else(|| NONE.to_owned()),
            main_checkout: format!(
                "main checkout: {}",
                value.main_checkout.as_deref().unwrap_or(NONE)
            ),
        }
    }
}

impl std::fmt::Debug for EnvValuesCard {
    /// Leaves out the values, which can hold credentials.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EnvValuesCard")
            .field("title", &self.title)
            .field("rows", &self.rows)
            .field("notice", &self.notice)
            .finish()
    }
}

impl std::fmt::Debug for EnvValueRow {
    /// Leaves out the values, which can hold credentials.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("EnvValueRow")
            .field("key", &self.key)
            .finish_non_exhaustive()
    }
}
