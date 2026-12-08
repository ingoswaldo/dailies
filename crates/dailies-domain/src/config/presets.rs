//! Stack presets (PR-5, ADR-0008): Dailies' built-in defaults for one kind of project. A
//! project's config names its preset with `stack` and states only what differs.

use std::error::Error;
use std::fmt;
use std::str::FromStr;

use serde::Deserialize;

use super::schema::{BaseBranch, DependencyPair, Layer};
use crate::environment::ProcessSpec;

/// The laravel preset as requirements §9 lists it, except for what depends on the project:
/// the base branch, the JavaScript dependency pair, which follows the lockfile the project
/// has, and `vite`, which runs only when the project has a `package.json`. It never runs
/// `php artisan key:generate`: a new `APP_KEY` makes encrypted columns and stored sessions
/// in a cloned database unreadable.
///
/// `server` and `vite` replace what `artisan dev` lists by those names, so the app works
/// under the HTTPS session URL unchanged (EN-15, ADR-0010): PHP's own server, as `php
/// artisan serve` runs it, with Dailies' router telling Laravel the request is HTTPS; and
/// Vite on its own port on loopback, which Chrome lets an HTTPS page load from.
const LARAVEL: &str = r#"
# A new worktree has only what git tracks; the session's env file starts as a copy of the
# main checkout's.
[copy]
files = [".env"]

[env]
file = ".env"

[env.set]
APP_URL = "{{url}}"
DB_DATABASE = "{{database}}"
SESSION_DOMAIN = "{{domain}}"
# Without the port too: with clean URLs the port is 443, which a browser's Origin leaves out.
SANCTUM_STATEFUL_DOMAINS = "{{domain}},{{domain}}:{{proxy_port}}"
SERVER_PORT = "{{ports.server}}"

# Each session gets its own copy of the main checkout's database, which DB_DATABASE names:
# without a mode it would get none, and `{{database}}` would have no value.
[database]
mode = "clone"

[database.connection]
keys = "DB_*"

# Sail's admin login (ADR-0007); its app user can't create databases.
[database.admin]
user = "root"
password_env = "DB_PASSWORD"

[[install]]
lockfile = "composer.lock"
dir = "vendor"
command = "composer install"
# A cloned vendor skipped the scripts composer install runs, which make untracked files
# such as Filament's published assets.
after_clone = "composer run-script post-autoload-dump"

[processes]
from = "artisan-dev"
server = "php -S 127.0.0.1:{{ports.server}} -t public '{{laravel.router}}'"

[proxy]
process = "server"
"#;

/// A kind of project Dailies has a stack preset for.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Deserialize)]
#[serde(try_from = "String")]
pub enum Stack {
    Laravel,
}

impl Stack {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Laravel => "laravel",
        }
    }

    /// The preset's values for a checkout. `has_file` says whether the checkout has a file
    /// with this name at its top.
    pub fn preset(self, has_file: impl Fn(&str) -> bool) -> Layer {
        match self {
            Self::Laravel => {
                let mut layer = Layer::parse(LARAVEL).expect("the laravel preset is valid");
                layer.base_branch = Some(BaseBranch::MainCheckout);
                let manager = JsPackageManager::detect(&has_file);
                layer
                    .install
                    .get_or_insert_default()
                    .push(manager.dependency_pair());
                if has_file("package.json") {
                    let vite = manager
                        .vite_command()
                        .parse()
                        .expect("vite commands name only the vite port");
                    layer.processes.entries.insert(
                        "vite".parse().expect("`vite` is a valid process name"),
                        vite,
                    );
                }
                layer
            }
        }
    }
}

/// Where a stack keeps its database migrations, and the command that runs them: after Keep,
/// the main checkout may need it for the migrations the merge added (RV-6).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Migrations {
    /// The folder, relative to the top of the checkout.
    pub dir: &'static str,
    pub command: &'static str,
}

impl Stack {
    /// The stack's migrations, if it has them.
    pub fn migrations(self) -> Option<Migrations> {
        match self {
            Self::Laravel => Some(Migrations {
                dir: "database/migrations",
                command: "php artisan migrate",
            }),
        }
    }
}

impl Stack {
    /// The processes an environment runs when the preset's process source isn't there:
    /// for laravel, a Laravel without `artisan dev` (before 13), which gets a queue
    /// listener here, and `server` and `vite` from the preset's `[processes]` entries.
    pub fn fallback_processes(self) -> Vec<ProcessSpec> {
        match self {
            Self::Laravel => vec![ProcessSpec {
                name: "queue".parse().expect("`queue` is a valid process name"),
                command: "php artisan queue:listen --tries=1"
                    .parse()
                    .expect("the queue command has no placeholders"),
            }],
        }
    }
}

impl FromStr for Stack {
    type Err = UnknownStack;

    fn from_str(name: &str) -> Result<Self, Self::Err> {
        match name {
            "laravel" => Ok(Self::Laravel),
            _ => Err(UnknownStack(name.to_owned())),
        }
    }
}

impl TryFrom<String> for Stack {
    type Error = UnknownStack;

    fn try_from(name: String) -> Result<Self, Self::Error> {
        name.parse()
    }
}

impl fmt::Display for Stack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A `stack` that names no preset.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnknownStack(String);

impl fmt::Display for UnknownStack {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "there is no stack preset `{}`; the stack presets are: laravel",
            self.0
        )
    }
}

impl Error for UnknownStack {}

/// The JavaScript package managers a preset tells apart by their lockfiles.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum JsPackageManager {
    Npm,
    Pnpm,
    Yarn,
}

impl JsPackageManager {
    /// The package manager whose lockfile the checkout has: npm, pnpm or yarn, in that
    /// order. npm when it has none of them, as Laravel's own scripts use npm.
    fn detect(has_file: impl Fn(&str) -> bool) -> Self {
        [Self::Npm, Self::Pnpm, Self::Yarn]
            .into_iter()
            .find(|manager| has_file(manager.lockfile()))
            .unwrap_or(Self::Npm)
    }

    fn lockfile(self) -> &'static str {
        match self {
            Self::Npm => "package-lock.json",
            Self::Pnpm => "pnpm-lock.yaml",
            Self::Yarn => "yarn.lock",
        }
    }

    /// Installs exactly what the lockfile lists, without changing it.
    fn install_command(self) -> &'static str {
        match self {
            Self::Npm => "npm ci",
            Self::Pnpm => "pnpm install --frozen-lockfile",
            Self::Yarn => "yarn install --frozen-lockfile",
        }
    }

    /// Runs the `dev` script of `package.json`, as Laravel's own `artisan dev` does, with
    /// Vite on loopback on the port Dailies gave it, failing rather than taking another.
    /// npm passes arguments to the script only after `--`; pnpm and yarn pass them as they
    /// are, and pnpm would pass a `--` on too.
    fn vite_command(self) -> &'static str {
        match self {
            Self::Npm => "npm run dev -- --host 127.0.0.1 --port {{ports.vite}} --strictPort",
            Self::Pnpm => "pnpm run dev --host 127.0.0.1 --port {{ports.vite}} --strictPort",
            Self::Yarn => "yarn run dev --host 127.0.0.1 --port {{ports.vite}} --strictPort",
        }
    }

    fn dependency_pair(self) -> DependencyPair {
        DependencyPair {
            lockfile: self
                .lockfile()
                .parse()
                .expect("lockfile names are checkout paths"),
            dir: "node_modules"
                .parse()
                .expect("`node_modules` is a checkout path"),
            command: self
                .install_command()
                .parse()
                .expect("install commands have no placeholders"),
            after_clone: None,
        }
    }
}
