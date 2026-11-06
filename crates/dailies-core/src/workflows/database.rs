//! What creating and cutting a session database share (EN-3, ADR-0007): the connection a
//! checkout's env file names, and the admin login that makes and drops session databases.

use std::io;
use std::path::Path;

use dailies_domain::checkout_path::CheckoutPath;
use dailies_domain::config::merge::{AdminConfig, DatabaseConfig};
use dailies_domain::database::{Connection, ConnectionError, Login, admin_login, connection};

use crate::env;

/// The connection that the env file `env_file` of `checkout` names through
/// `[database.connection] keys`, read as the main checkout at `main_checkout` sees it,
/// along with the env file's text.
pub(crate) async fn read_connection(
    config: &DatabaseConfig,
    checkout: &Path,
    env_file: &CheckoutPath,
    main_checkout: &Path,
) -> Result<(Connection, String), ReadConnectionError> {
    let keys = config
        .connection
        .keys
        .as_ref()
        .ok_or(ReadConnectionError::NoKeys)?;
    let env = env::read_env_file(checkout, env_file)
        .await
        .map_err(|source| ReadConnectionError::ReadEnv {
            file: env_file.clone(),
            source,
        })?;
    let connection = connection(&keys.value, &env, main_checkout).map_err(|source| {
        ReadConnectionError::Connection {
            file: env_file.clone(),
            source,
        }
    })?;
    Ok((connection, env))
}

/// The admin login `[database.admin]` names, with its password from `env`, the env file's
/// text; `app`, the app's own login, when it names no user.
pub(crate) fn admin(config: &AdminConfig, env: &str, app: &Login) -> Login {
    let user = config.user.as_ref().map(|user| user.value.as_str());
    let password_env = config.password_env.as_ref().map(|key| key.value.as_str());
    admin_login(user, password_env, env, app)
}

/// Why a checkout's database connection couldn't be read.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ReadConnectionError {
    #[error(
        "[database] mode is set, but [database.connection] keys doesn't say which env file \
         keys hold the connection"
    )]
    NoKeys,
    #[error("could not read the env file {file}")]
    ReadEnv {
        file: CheckoutPath,
        #[source]
        source: io::Error,
    },
    #[error("could not read the database connection from the env file {file}")]
    Connection {
        file: CheckoutPath,
        #[source]
        source: ConnectionError,
    },
}
