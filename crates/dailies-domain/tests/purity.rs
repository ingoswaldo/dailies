//! `dailies-domain` stays pure: no I/O and no async (architecture §4.1).
//!
//! Every crate it uses at run time has to be on `ALLOWED_RUNTIME_CRATES`. Proc macros don't
//! count, because they only run at compile time. Adding a crate to the list is a design
//! decision: check first that it does no I/O and needs no async runtime.

use std::collections::BTreeSet;
use std::process::Command;

/// The crates `dailies-domain` may use at run time, itself included.
const ALLOWED_RUNTIME_CRATES: &[&str] = &["dailies-domain"];

#[test]
fn domain_uses_only_allowed_crates() {
    let output = Command::new(env!("CARGO"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .args(["tree", "--package", "dailies-domain"])
        .args(["--edges", "normal,no-proc-macro", "--target", "all"])
        .args(["--prefix", "none", "--format", "{p}"])
        .output()
        .expect("cargo should run");
    assert!(
        output.status.success(),
        "cargo tree failed:\n{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let tree = String::from_utf8_lossy(&output.stdout);
    let unexpected: BTreeSet<&str> = tree
        .lines()
        .filter_map(|line| line.split_whitespace().next())
        .filter(|name| !ALLOWED_RUNTIME_CRATES.contains(name))
        .collect();

    assert!(
        unexpected.is_empty(),
        "dailies-domain must do no I/O and no async (architecture §4.1), \
         but it now depends on {unexpected:?}. \
         If those crates do neither, add them to ALLOWED_RUNTIME_CRATES in {}.",
        file!()
    );
}
