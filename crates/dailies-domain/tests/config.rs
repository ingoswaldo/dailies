//! The per-repository config (PR-2, PR-5, requirements §9): parsing `.dailies.toml` and
//! `.dailies.local.toml`, merging them over the stack preset, and showing the result.

use dailies_domain::checkout_path::CheckoutPath;
use dailies_domain::config::merge::{Config, Origin, Sourced};
use dailies_domain::config::placeholders::Template;
use dailies_domain::config::presets::Stack;
use dailies_domain::config::schema::{BaseBranch, Layer};

/// The typical Laravel `.dailies.toml` of requirements §9.
const LARAVEL_FILE: &str = r#"
stack = "laravel"                  # stack preset: laravel (P0) | rails | node | django (P1)
default_mode = "worktree"          # worktree | single

[copy]
files = ["config/app.key"]         # copied into each worktree, besides the preset's .env
link  = ["storage/app/public"]     # symlinked to the main checkout

[database]
mode  = "clone"                    # shared | clone | empty
after = "php artisan migrate --force"   # runs after clone or empty, against the session database

[hooks]
after_create  = ["php artisan storage:link"]
before_delete = ["php artisan queue:clear"]
"#;

/// A `.dailies.local.toml` that overrides `LARAVEL_FILE` and the laravel preset, and adds a
/// process.
const LOCAL_OVERRIDE: &str = r#"
[database]
mode = "empty"                       # instead of .dailies.toml's clone

[database.admin]
password_env = "DB_ROOT_PASSWORD"    # instead of the preset's DB_PASSWORD

[processes]
reverb = "php artisan reverb:start --port={{ports.reverb}}"
"#;

/// What requirements §9 lists the laravel preset as supplying, for a project with an npm
/// lockfile. `base_branch` isn't TOML there ("<main checkout's current branch>"), so the
/// tests add it.
const SECTION_9_LARAVEL_PRESET: &str = r#"
[copy]
files = [".env"]                   # the session's env file starts as the main checkout's

[env]
file = ".env"                      # the env file Dailies rewrites

[env.set]                          # rewritten in the session's env file
APP_URL                  = "{{url}}"
DB_DATABASE              = "{{database}}"
SESSION_DOMAIN           = "{{domain}}"
SANCTUM_STATEFUL_DOMAINS = "{{domain}},{{domain}}:{{proxy_port}}"
SERVER_PORT              = "{{ports.server}}"

[database]
mode = "clone"                     # each session gets a copy of the main checkout's database

[database.connection]              # where the connection is read from
keys = "DB_*"                      # DB_CONNECTION, DB_HOST, DB_PORT, DB_DATABASE, DB_USERNAME, DB_PASSWORD

[database.admin]                   # Sail preset default: root with DB_PASSWORD
user         = "root"
password_env = "DB_PASSWORD"       # read from the session's env file

[[install]]                        # dependency pairs; npm, yarn and pnpm lockfiles are detected
lockfile    = "composer.lock"
dir         = "vendor"
command     = "composer install"
after_clone = "composer run-script post-autoload-dump"   # runs only when vendor was cloned

[[install]]
lockfile = "package-lock.json"
dir      = "node_modules"
command  = "npm ci"

[processes]
from   = "artisan-dev"             # process source; older Laravel falls back to a queue listener
server = "php -S 127.0.0.1:{{ports.server}} -t public '{{laravel.router}}'"   # requests read as HTTPS
vite   = "npm run dev -- --host 127.0.0.1 --port {{ports.vite}} --strictPort"  # with a package.json

[proxy]
process = "server"                 # the process that receives the session URL
"#;

/// A checkout's top-level files, as presets ask about them.
fn files(names: &'static [&'static str]) -> impl Fn(&str) -> bool {
    move |name| names.contains(&name)
}

/// The effective config of `.dailies.toml` holding `file` and `.dailies.local.toml` holding
/// `local`, for a checkout with a `package.json` and an npm lockfile.
fn merged(file: &str, local: &str) -> Config {
    let parse = |text| Layer::parse(text).unwrap_or_else(|error| panic!("{error}:\n{text}"));
    Config::merge(
        parse(file),
        parse(local),
        files(&["composer.lock", "package.json", "package-lock.json"]),
    )
}

/// A value and the origin it has, as strings.
fn shown<T: ToString>(sourced: Option<&Sourced<T>>) -> Option<(String, Origin)> {
    sourced.map(|sourced| (sourced.value.to_string(), sourced.origin))
}

const PRESET: Origin = Origin::Preset(Stack::Laravel);

/// The line `text` reports an error on, and its message.
fn parse_error(text: &str) -> (Option<usize>, String) {
    let Err(error) = Layer::parse(text) else {
        panic!("this parsed, but it should not:\n{text}");
    };
    (error.line(), error.to_string())
}

#[test]
fn the_typical_laravel_file_of_the_requirements_parses() {
    let layer = Layer::parse(LARAVEL_FILE).unwrap();

    assert_eq!(
        layer.copy.files,
        Some(vec!["config/app.key".parse().unwrap()])
    );
    assert_eq!(
        layer.database.after.map(|after| after.to_string()),
        Some("php artisan migrate --force".to_owned())
    );
}

#[test]
fn every_key_of_the_requirements_parses() {
    let text = r#"
        stack = "laravel"
        default_mode = "single"
        base_branch = "develop"

        [copy]
        files = [".env"]
        link = ["storage/app/public"]

        [env]
        file = ".env"

        [env.set]
        APP_URL = "{{url}}"

        [database]
        mode = "empty"
        after = "php artisan migrate --force"

        [database.connection]
        keys = "DB_*"

        [database.admin]
        user = "root"
        password_env = "DB_PASSWORD"

        [hooks]
        after_create = ["php artisan storage:link"]
        before_start = ["php artisan optimize:clear"]
        before_delete = ["php artisan queue:clear"]

        [[install]]
        lockfile = "composer.lock"
        dir = "vendor"
        command = "composer install"

        [processes]
        from = "artisan-dev"
        reverb = "php artisan reverb:start --port={{ports.reverb}}"

        [proxy]
        process = "server"
    "#;

    let layer = Layer::parse(text).unwrap_or_else(|error| panic!("{error}"));

    assert_eq!(layer.processes.entries.len(), 1);
    assert!(layer.processes.from.is_some());
    assert_eq!(layer.install.map(|pairs| pairs.len()), Some(1));
}

#[test]
fn an_empty_file_sets_nothing() {
    assert_eq!(Layer::parse("").unwrap(), Layer::default());
}

#[test]
fn an_unknown_key_is_an_error_naming_its_line() {
    let (line, message) = parse_error("stack = \"laravel\"\n\n[database]\nmod = \"clone\"\n");

    assert_eq!(line, Some(4));
    assert!(message.starts_with("line 4: "), "{message}");
    assert!(message.contains("unknown field `mod`"), "{message}");
    assert!(
        message.contains("`mode`"),
        "the keys it expected: {message}"
    );
}

#[test]
fn an_unknown_table_is_an_error_naming_its_line() {
    let (line, message) = parse_error("[copy]\nfiles = []\n\n[databse]\nmode = \"clone\"\n");

    assert_eq!(line, Some(4));
    assert!(message.contains("unknown field `databse`"), "{message}");
}

#[test]
fn an_install_pair_can_name_a_command_that_runs_after_its_folder_is_cloned() {
    let text = "[[install]]\nlockfile = \"composer.lock\"\ndir = \"vendor\"\n\
                command = \"composer install\"\nafter_clone = \"composer dump-autoload\"\n";

    let layer = Layer::parse(text).unwrap_or_else(|error| panic!("{error}"));

    let [pair] = layer.install.unwrap().try_into().unwrap();
    assert_eq!(
        pair.after_clone.as_ref().map(Template::as_str),
        Some("composer dump-autoload")
    );
}

#[test]
fn after_clone_is_optional_in_an_install_pair() {
    let text = "[[install]]\nlockfile = \"a\"\ndir = \"b\"\ncommand = \"c\"\n";

    let [pair] = Layer::parse(text)
        .unwrap()
        .install
        .unwrap()
        .try_into()
        .unwrap();

    assert_eq!(pair.after_clone, None);
}

#[test]
fn an_unknown_key_in_an_install_pair_is_an_error() {
    let text = "[[install]]\nlockfile = \"a\"\ndir = \"b\"\ncommand = \"c\"\ncmd = \"d\"\n";

    let (line, message) = parse_error(text);

    assert_eq!(line, Some(5));
    assert!(message.contains("unknown field `cmd`"), "{message}");
}

#[test]
fn an_unknown_placeholder_is_an_error_when_the_file_loads_naming_its_line() {
    let text = "[env.set]\nAPP_URL = \"{{url}}\"\nSESSION_DOMAIN = \"{{domian}}\"\n";

    let (line, message) = parse_error(text);

    assert_eq!(line, Some(3));
    assert!(
        message.contains("unknown placeholder `{{domian}}`"),
        "{message}"
    );
}

#[test]
fn placeholders_are_checked_in_every_command() {
    for text in [
        "[database]\nafter = \"{{nope}}\"\n",
        "[hooks]\nafter_create = [\"{{nope}}\"]\n",
        "[processes]\nweb = \"{{nope}}\"\n",
        "[[install]]\nlockfile = \"a\"\ndir = \"b\"\ncommand = \"{{nope}}\"\n",
        "[[install]]\nlockfile = \"a\"\ndir = \"b\"\ncommand = \"c\"\nafter_clone = \"{{nope}}\"\n",
    ] {
        let (_, message) = parse_error(text);
        assert!(message.contains("{{nope}}"), "{text}: {message}");
    }
}

#[test]
fn an_unknown_stack_is_an_error_naming_its_line_and_the_known_stacks() {
    let (line, message) = parse_error("\nstack = \"rails\"\n");

    assert_eq!(line, Some(2));
    assert!(message.contains("`rails`"), "{message}");
    assert!(message.contains("laravel"), "{message}");
}

#[test]
fn an_unknown_process_source_is_an_error() {
    let (line, message) = parse_error("[processes]\nfrom = \"procfile\"\n");

    assert_eq!(line, Some(2));
    assert!(message.contains("artisan-dev"), "{message}");
}

#[test]
fn a_bad_process_name_is_an_error_naming_its_line() {
    let (line, message) = parse_error("[processes]\nweb = \"a\"\nQueue = \"b\"\n");

    assert_eq!(line, Some(3));
    assert!(
        message.contains("`Queue` is not a valid process name"),
        "{message}"
    );
}

#[test]
fn a_value_of_the_wrong_type_is_an_error_naming_its_line() {
    let (line, message) = parse_error("[copy]\nfiles = \".env\"\n");

    assert_eq!(line, Some(2));
    assert!(message.contains("invalid type"), "{message}");
}

#[test]
fn a_copy_path_that_leaves_the_checkout_is_an_error_naming_its_line() {
    for (text, path) in [
        ("[copy]\nfiles = [\".env\", \"../x\"]\n", "`../x`"),
        (
            "[copy]\nfiles = [\"storage/../../x\"]\n",
            "`storage/../../x`",
        ),
        ("[copy]\nlink = [\"/etc/hosts\"]\n", "`/etc/hosts`"),
    ] {
        let (line, message) = parse_error(text);

        assert_eq!(line, Some(2), "{text}: {message}");
        assert!(message.contains(path), "{text}: {message}");
        assert!(message.contains("inside the checkout"), "{text}: {message}");
    }
}

#[test]
fn a_copy_path_that_names_no_file_is_an_error() {
    for text in ["[copy]\nfiles = [\"\"]\n", "[copy]\nlink = [\".\"]\n"] {
        let (line, _) = parse_error(text);

        assert_eq!(line, Some(2), "{text}");
    }
}

#[test]
fn an_env_key_that_is_not_a_variable_name_is_an_error_naming_its_line() {
    for key in [
        "\"APP URL\"",
        "\"1APP\"",
        "\"APP-URL\"",
        "\"APP=URL\"",
        "\"\"",
    ] {
        let (line, message) = parse_error(&format!("[env.set]\nAPP_NAME = \"x\"\n{key} = \"y\"\n"));

        assert_eq!(line, Some(3), "{key}: {message}");
        assert!(message.contains("env variable name"), "{key}: {message}");
    }
}

#[test]
fn an_env_file_that_leaves_the_checkout_is_an_error_naming_its_line() {
    for path in ["../main/.env", "/etc/hosts", ""] {
        let (line, message) = parse_error(&format!("[env]\nfile = \"{path}\"\n"));

        assert_eq!(line, Some(2), "{path}: {message}");
        assert!(message.contains("inside the checkout"), "{path}: {message}");
    }
}

#[test]
fn an_install_pair_whose_lockfile_or_dir_leaves_the_checkout_is_an_error_naming_its_line() {
    for (lockfile, dir) in [
        ("../main/composer.lock", "vendor"),
        ("composer.lock", "/usr/local/vendor"),
        ("composer.lock", "frontend/../../vendor"),
        ("", "vendor"),
    ] {
        let text = format!(
            "[[install]]\nlockfile = \"{lockfile}\"\ndir = \"{dir}\"\ncommand = \"composer install\"\n"
        );

        let (line, message) = parse_error(&text);

        let expected = if lockfile == "composer.lock" { 3 } else { 2 };
        assert_eq!(line, Some(expected), "{text}: {message}");
        assert!(message.contains("inside the checkout"), "{text}: {message}");
    }
}

#[test]
fn text_that_is_not_toml_is_an_error_naming_its_line() {
    let (line, _) = parse_error("[processes\nweb = 1\n");

    assert_eq!(line, Some(1));
}

#[test]
fn the_laravel_preset_supplies_what_the_requirements_list() {
    let mut expected = Layer::parse(SECTION_9_LARAVEL_PRESET).unwrap();
    expected.base_branch = Some(BaseBranch::MainCheckout);

    let preset = Stack::Laravel.preset(files(&[
        "artisan",
        "composer.lock",
        "package.json",
        "package-lock.json",
    ]));

    assert_eq!(preset, expected);
}

#[test]
fn the_laravel_preset_installs_with_the_package_manager_whose_lockfile_the_project_has() {
    for (lockfile, command) in [
        ("package-lock.json", "npm ci"),
        ("pnpm-lock.yaml", "pnpm install --frozen-lockfile"),
        ("yarn.lock", "yarn install --frozen-lockfile"),
    ] {
        let preset = Stack::Laravel.preset(|name| name == lockfile);

        let pairs = preset.install.unwrap();
        let [composer, javascript] = pairs.as_slice() else {
            panic!("{lockfile}: expected two dependency pairs: {pairs:?}");
        };
        assert_eq!(composer.lockfile.as_str(), "composer.lock");
        assert_eq!(javascript.lockfile.as_str(), lockfile);
        assert_eq!(javascript.dir.as_str(), "node_modules");
        assert_eq!(javascript.command.as_str(), command);
    }
}

#[test]
fn with_several_javascript_lockfiles_the_laravel_preset_prefers_npm_then_pnpm() {
    let both = Stack::Laravel.preset(files(&["yarn.lock", "pnpm-lock.yaml"]));
    let all = Stack::Laravel.preset(files(&["yarn.lock", "pnpm-lock.yaml", "package-lock.json"]));

    assert_eq!(both.install.unwrap()[1].lockfile.as_str(), "pnpm-lock.yaml");
    assert_eq!(
        all.install.unwrap()[1].lockfile.as_str(),
        "package-lock.json"
    );
}

#[test]
fn without_a_javascript_lockfile_the_laravel_preset_assumes_npm() {
    let preset = Stack::Laravel.preset(files(&[]));

    assert_eq!(preset.install.unwrap()[1].command.as_str(), "npm ci");
}

#[test]
fn the_local_file_wins_over_the_repository_file_which_wins_over_the_preset() {
    let config = merged(
        "stack = \"laravel\"\n[database.admin]\nuser = \"admin\"\n[proxy]\nprocess = \"web\"\n",
        "[database.admin]\nuser = \"me\"\n",
    );

    let admin = &config.database.admin;
    assert_eq!(
        shown(admin.user.as_ref()),
        Some(("me".to_owned(), Origin::Local))
    );
    assert_eq!(
        shown(config.proxy.process.as_ref()),
        Some(("web".to_owned(), Origin::File))
    );
    assert_eq!(
        shown(admin.password_env.as_ref()),
        Some(("DB_PASSWORD".to_owned(), PRESET))
    );
    assert_eq!(
        shown(config.stack.as_ref()),
        Some(("laravel".to_owned(), Origin::File))
    );
}

/// The paths of `paths`, each with the source that named it.
fn copied(paths: &[Sourced<CheckoutPath>]) -> Vec<(&str, Origin)> {
    paths
        .iter()
        .map(|path| (path.value.as_str(), path.origin))
        .collect()
}

#[test]
fn copy_lists_add_up_across_sources_each_path_once() {
    let config = merged(
        "stack = \"laravel\"\n[copy]\nfiles = [\"config/master.key\", \"./.env\"]\nlink = [\"storage/app/public\"]\n",
        "[copy]\nfiles = [\"certs\"]\nlink = [\"storage/app/public\", \"shared\"]\n",
    );

    assert_eq!(
        copied(&config.copy.files),
        [
            (".env", PRESET),
            ("config/master.key", Origin::File),
            ("certs", Origin::Local),
        ]
    );
    assert_eq!(
        copied(&config.copy.link),
        [
            ("storage/app/public", Origin::File),
            ("shared", Origin::Local)
        ]
    );
}

#[test]
fn a_path_any_source_links_is_linked_and_not_copied() {
    let linked_by_the_project = merged("stack = \"laravel\"\n[copy]\nlink = [\".env\"]\n", "");
    let copied_after_a_link = merged(
        "[copy]\nlink = [\"config/app.key\"]\n",
        "[copy]\nfiles = [\"config/app.key\"]\n",
    );

    assert_eq!(copied(&linked_by_the_project.copy.files), []);
    assert_eq!(
        copied(&linked_by_the_project.copy.link),
        [(".env", Origin::File)]
    );
    assert_eq!(copied(&copied_after_a_link.copy.files), []);
    assert_eq!(
        copied(&copied_after_a_link.copy.link),
        [("config/app.key", Origin::File)]
    );
}

#[test]
fn copy_paths_from_several_sources_show_each_with_its_source_and_read_back() {
    let config = merged(
        "stack = \"laravel\"\n[copy]\nfiles = [\"config/master.key\"]\n",
        "",
    );
    let shown = config.to_string();

    assert!(
        shown.contains(
            "files = [\n  \".env\",               # laravel preset\n  \"config/master.key\",  # .dailies.toml\n]\n"
        ),
        "{shown}"
    );
    let read_back = Layer::parse(&shown).unwrap_or_else(|error| panic!("{error}"));
    assert_eq!(
        read_back.copy.files,
        Some(vec![
            ".env".parse().unwrap(),
            "config/master.key".parse().unwrap()
        ])
    );
}

#[test]
fn env_values_merge_key_by_key() {
    let config = merged(
        "stack = \"laravel\"\n[env.set]\nAPP_URL = \"{{url}}/app\"\nAPP_NAME = \"{{session}}\"\n",
        "[env.set]\nAPP_NAME = \"mine\"\n",
    );

    let set = &config.env.set;
    assert_eq!(
        shown(set.get("APP_URL")),
        Some(("{{url}}/app".to_owned(), Origin::File))
    );
    assert_eq!(
        shown(set.get("APP_NAME")),
        Some(("mine".to_owned(), Origin::Local))
    );
    assert_eq!(
        shown(set.get("DB_DATABASE")),
        Some(("{{database}}".to_owned(), PRESET))
    );
}

#[test]
fn processes_add_to_or_replace_by_name_the_ones_before_them() {
    let config = merged(
        "[processes]\nweb = \"php -S 127.0.0.1:{{ports.web}}\"\nqueue = \"php artisan queue:work\"\n",
        "[processes]\nqueue = \"php artisan queue:listen\"\nreverb = \"php artisan reverb:start\"\n",
    );

    let entries: Vec<(String, String, Origin)> = config
        .processes
        .entries
        .iter()
        .map(|(name, command)| (name.to_string(), command.value.to_string(), command.origin))
        .collect();
    assert_eq!(
        entries,
        [
            (
                "queue".to_owned(),
                "php artisan queue:listen".to_owned(),
                Origin::Local
            ),
            (
                "reverb".to_owned(),
                "php artisan reverb:start".to_owned(),
                Origin::Local
            ),
            (
                "web".to_owned(),
                "php -S 127.0.0.1:{{ports.web}}".to_owned(),
                Origin::File
            ),
        ]
    );
}

#[test]
fn a_list_replaces_the_whole_list_before_it() {
    let config = merged(
        "stack = \"laravel\"\n[[install]]\nlockfile = \"bun.lock\"\ndir = \"node_modules\"\ncommand = \"bun install\"\n",
        "[copy]\nfiles = [\".env\"]\n",
    );

    let install = config.install.unwrap();
    assert_eq!(install.origin, Origin::File);
    let lockfiles: Vec<&str> = install
        .value
        .iter()
        .map(|pair| pair.lockfile.as_str())
        .collect();
    assert_eq!(lockfiles, ["bun.lock"]);
}

#[test]
fn a_project_that_lists_its_pairs_sets_or_clears_the_presets_after_clone() {
    let config = merged(
        "stack = \"laravel\"\n\
         [[install]]\nlockfile = \"composer.lock\"\ndir = \"vendor\"\n\
         command = \"composer install\"\nafter_clone = \"php artisan filament:upgrade\"\n\
         [[install]]\nlockfile = \"backend/composer.lock\"\ndir = \"backend/vendor\"\n\
         command = \"composer install\"\n",
        "",
    );

    let install = config.install.unwrap();
    assert_eq!(install.origin, Origin::File);
    let after_clone: Vec<Option<&str>> = install
        .value
        .iter()
        .map(|pair| pair.after_clone.as_ref().map(Template::as_str))
        .collect();
    assert_eq!(after_clone, [Some("php artisan filament:upgrade"), None]);
}

#[test]
fn without_a_stack_there_is_no_preset() {
    let config = merged(
        "[processes]\nweb = \"php -S 127.0.0.1:{{ports.web}}\"\n",
        "",
    );

    assert_eq!(config.stack, None);
    assert_eq!(config.proxy.process, None);
    assert_eq!(config.env.file, None);
    assert_eq!(config.processes.entries.len(), 1);
}

#[test]
fn a_stack_named_only_in_the_local_file_still_brings_its_preset() {
    let config = merged("", "stack = \"laravel\"\n");

    assert_eq!(
        shown(config.stack.as_ref()),
        Some(("laravel".to_owned(), Origin::Local))
    );
    assert_eq!(
        shown(config.proxy.process.as_ref()),
        Some(("server".to_owned(), PRESET))
    );
}

#[test]
fn the_effective_config_of_a_laravel_project_shows_where_each_value_came_from() {
    insta::assert_snapshot!(merged(LARAVEL_FILE, "").to_string());
}

#[test]
fn the_effective_config_of_a_laravel_project_with_a_local_override() {
    insta::assert_snapshot!(merged(LARAVEL_FILE, LOCAL_OVERRIDE).to_string());
}

#[test]
fn the_laravel_preset_never_generates_an_app_key() {
    let shown = merged("stack = \"laravel\"\n", "").to_string();

    assert!(!shown.contains("key:generate"), "{shown}");
}

#[test]
fn the_shown_config_is_toml_that_reads_back_as_the_same_values() {
    let file = r#"
        base_branch = "release/2.0"

        [env.set]
        APP_NAME = 'say "hi" \ {{session}}'

        [processes]
        web = "printf '%s\n' \"{{url}}\""
    "#;
    let config = merged(file, "");

    let shown = Layer::parse(&config.to_string()).unwrap_or_else(|error| panic!("{error}"));

    assert_eq!(shown, Layer::parse(file).unwrap());
}

#[test]
fn a_config_that_sets_nothing_says_so() {
    assert_eq!(
        merged("", "").to_string(),
        "# Nothing is set: no stack preset, .dailies.toml or .dailies.local.toml sets a value.\n"
    );
}

#[test]
fn an_empty_base_branch_is_an_error_naming_its_line() {
    let (line, message) = parse_error("stack = \"laravel\"\nbase_branch = \" \"\n");

    assert_eq!(line, Some(2));
    assert!(message.contains("base_branch can't be empty"), "{message}");
}

/// The fallback processes of `config`, as `(name, command)` pairs.
fn fallback(config: &Config) -> Vec<(String, String)> {
    config
        .processes
        .fallback
        .iter()
        .map(|spec| (spec.name.to_string(), spec.command.to_string()))
        .collect()
}

/// The `[processes]` entry `name` of `config`, as its command and origin.
fn process_entry(config: &Config, name: &str) -> Option<(String, Origin)> {
    let name = name.parse().expect("tests ask for valid process names");
    shown(config.processes.entries.get(&name))
}

#[test]
fn without_artisan_dev_the_laravel_preset_falls_back_to_a_queue_listener() {
    let config = merged("stack = \"laravel\"\n", "");

    assert_eq!(
        fallback(&config),
        [(
            "queue".to_owned(),
            "php artisan queue:listen --tries=1".to_owned()
        )]
    );
}

#[test]
fn the_laravel_server_is_phps_own_server_with_the_router_that_marks_requests_https() {
    let config = merged("stack = \"laravel\"\n", "");

    assert_eq!(
        process_entry(&config, "server"),
        Some((
            "php -S 127.0.0.1:{{ports.server}} -t public '{{laravel.router}}'".to_owned(),
            PRESET
        ))
    );
}

#[test]
fn the_laravel_vite_runs_on_loopback_on_its_own_port_with_the_projects_package_manager() {
    for (lockfile, command) in [
        (
            "package-lock.json",
            "npm run dev -- --host 127.0.0.1 --port {{ports.vite}} --strictPort",
        ),
        (
            "pnpm-lock.yaml",
            "pnpm run dev --host 127.0.0.1 --port {{ports.vite}} --strictPort",
        ),
        (
            "yarn.lock",
            "yarn run dev --host 127.0.0.1 --port {{ports.vite}} --strictPort",
        ),
    ] {
        let config = Config::merge(
            Layer::parse("stack = \"laravel\"\n").unwrap(),
            Layer::default(),
            |name| name == lockfile || name == "package.json",
        );

        assert_eq!(
            process_entry(&config, "vite"),
            Some((command.to_owned(), PRESET)),
            "{lockfile}"
        );
    }
}

#[test]
fn without_a_package_json_the_laravel_preset_runs_no_vite() {
    let config = Config::merge(
        Layer::parse("stack = \"laravel\"\n").unwrap(),
        Layer::default(),
        files(&["composer.lock"]),
    );

    assert_eq!(process_entry(&config, "vite"), None);
}

#[test]
fn without_a_stack_there_are_no_fallback_processes() {
    let config = merged(
        "[processes]\nweb = \"php -S 127.0.0.1:{{ports.web}}\"\n",
        "",
    );

    assert_eq!(fallback(&config), Vec::new());
}

#[test]
fn a_project_merges_on_keep_unless_its_config_sets_the_pull_request_landing_mode() {
    use dailies_domain::pull_request::LandingMode;

    assert_eq!(merged("", "").landing_mode(), LandingMode::Merge);
    assert_eq!(
        merged("landing = \"pull-request\"\n", "").landing_mode(),
        LandingMode::PullRequest
    );
    assert_eq!(
        merged("landing = \"pull-request\"\n", "landing = \"merge\"\n").landing_mode(),
        LandingMode::Merge,
        "the local file wins"
    );
}

#[test]
fn the_effective_config_shows_the_landing_mode_and_where_it_came_from() {
    let shown = merged("", "landing = \"pull-request\"\n").to_string();

    assert!(
        shown.contains("landing = \"pull-request\"  # .dailies.local.toml"),
        "{shown}"
    );
}

#[test]
fn an_unknown_landing_mode_is_an_error_naming_the_known_ones() {
    let (line, message) = parse_error("\nlanding = \"rebase\"\n");

    assert_eq!(line, Some(2));
    assert!(
        message.contains("`merge`") && message.contains("`pull-request`"),
        "{message}"
    );
}

#[test]
fn the_env_value_naming_the_session_database_is_the_first_with_database_or_database_url() {
    let named = |file: &str| {
        merged(file, "")
            .env
            .naming_database()
            .map(|(key, template)| (key.to_string(), template.origin))
    };

    assert_eq!(
        named("stack = \"laravel\"\n"),
        Some(("DB_DATABASE".to_owned(), PRESET))
    );
    assert_eq!(
        named("[env.set]\nAPP_URL = \"{{url}}\"\nDATABASE_URL = \"{{database_url}}\"\n"),
        Some(("DATABASE_URL".to_owned(), Origin::File))
    );
    assert_eq!(named("[env.set]\nAPP_URL = \"{{url}}\"\n"), None);
}
