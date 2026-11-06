//! Rewriting a worktree session's env file (EN-4, ADR-0005): golden files of a Laravel
//! `.env` before and after the laravel preset's `[env.set]` is applied.

use std::collections::BTreeMap;

use dailies_domain::config::merge::Config;
use dailies_domain::config::placeholders::Placeholder;
use dailies_domain::config::schema::Layer;
use dailies_domain::env_file::{EnvKey, rewrite};

/// The `.env` of a Laravel project on Sail, as a developer has it in the main checkout.
const LARAVEL: &str = include_str!("fixtures/laravel.env");

/// `LARAVEL` rewritten for the session `feat-x` of the project `shop`, written by hand.
const LARAVEL_SESSION: &str = include_str!("fixtures/laravel.session.env");

/// What the placeholders stand for in the session `feat-x` of the project `shop`.
fn session_value(placeholder: &Placeholder) -> Option<String> {
    let value = match placeholder {
        Placeholder::Url => "https://feat-x.shop.localhost:7443",
        Placeholder::Domain => "feat-x.shop.localhost",
        Placeholder::ProxyPort => "7443",
        Placeholder::Database => "shop_feat_x",
        Placeholder::Port(process) if process.as_str() == "server" => "20417",
        // The laravel preset's [env.set] names none of these.
        Placeholder::Session
        | Placeholder::Branch
        | Placeholder::DatabaseUrl
        | Placeholder::Port(_)
        | Placeholder::TlsCert
        | Placeholder::TlsKey
        | Placeholder::LaravelRouter => return None,
    };
    Some(value.to_owned())
}

/// The laravel preset's `[env.set]`, filled in for the session.
fn laravel_values() -> BTreeMap<EnvKey, String> {
    let file = Layer::parse("stack = \"laravel\"\n").expect("the file parses");
    let config = Config::merge(file, Layer::default(), |_| false);
    config
        .env
        .set
        .into_iter()
        .map(|(key, template)| {
            let value = template
                .value
                .render(session_value)
                .unwrap_or_else(|error| panic!("{key}: {error}"));
            (key, value)
        })
        .collect()
}

#[test]
fn a_laravel_env_file_gets_the_sessions_values_and_keeps_every_other_line() {
    let rewritten = rewrite(LARAVEL, &laravel_values());

    assert_eq!(rewritten, LARAVEL_SESSION);
}

#[test]
fn session_domain_becomes_the_session_host_without_its_port() {
    let rewritten = rewrite(LARAVEL, &laravel_values());

    let domains: Vec<&str> = rewritten
        .lines()
        .filter(|line| line.starts_with("SESSION_DOMAIN="))
        .collect();
    assert_eq!(domains, ["SESSION_DOMAIN=feat-x.shop.localhost"]);
}

#[test]
fn rewriting_twice_gives_the_same_file() {
    let values = laravel_values();
    let once = rewrite(LARAVEL, &values);

    let twice = rewrite(&once, &values);

    assert_eq!(twice, once);
}
