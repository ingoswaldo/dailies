//! Dailies' router for PHP's built-in server, which the laravel preset's `server` runs so
//! a Laravel app sees its requests as HTTPS (EN-15, ADR-0010). The host writes it into
//! `$DAILIES_HOME` when it starts, and commands name it as `{{laravel.router}}`.

use std::fs;
use std::io;
use std::path::Path;

const ROUTER: &str = include_str!("../../resources/laravel/router.php");

/// Writes the router to `path`, replacing what an older Dailies wrote there.
pub(crate) fn write(path: &Path) -> io::Result<()> {
    if fs::read_to_string(path).is_ok_and(|text| text == ROUTER) {
        return Ok(());
    }
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::write(path, ROUTER)
}
