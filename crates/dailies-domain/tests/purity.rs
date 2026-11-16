//! `dailies-domain` stays pure: no I/O and no async (architecture §4.1).
//!
//! Two guards keep it that way:
//! - Every crate it uses at run time has to be on `ALLOWED_RUNTIME_CRATES`. Proc macros don't
//!   count, because they only run at compile time. Adding a crate to the list is a design
//!   decision: check first that it does no I/O and needs no async runtime.
//! - Its own source names none of `FORBIDDEN_STD_MODULES` and contains no `async` or `.await`.
//!   Domain code takes what those modules would produce as arguments instead.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use syn::visit::{self, Visit};
use syn::{ExprAsync, ExprAwait, ExprClosure, Ident, Signature, UseTree};

/// The crates `dailies-domain` may use at run time, itself included. serde and toml (with
/// the crates toml is built from) parse config text that the caller has already read;
/// indexmap (with hashbrown and equivalent, what it is built from) keeps `[env.set]` in the
/// order the config writes it. None does I/O or needs a runtime.
const ALLOWED_RUNTIME_CRATES: &[&str] = &[
    "dailies-domain",
    "equivalent",
    "hashbrown",
    "indexmap",
    "serde",
    "serde_core",
    "serde_spanned",
    "toml",
    "toml_datetime",
    "toml_parser",
    "toml_writer",
    "winnow",
];

/// The `std` modules that reach outside the process or drive async code.
const FORBIDDEN_STD_MODULES: &[&str] = &["env", "fs", "future", "io", "net", "process", "task"];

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

#[test]
fn domain_source_does_no_io_and_no_async() {
    let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));

    let mut impurities = Vec::new();
    for file in rust_files(&crate_dir.join("src")) {
        let source = fs::read_to_string(&file).unwrap();
        let syntax = syn::parse_file(&source)
            .unwrap_or_else(|err| panic!("{} does not parse: {err}", file.display()));
        let mut finder = ImpurityFinder::default();
        finder.visit_file(&syntax);
        let shown = file.strip_prefix(crate_dir).unwrap().display().to_string();
        for what in finder.found {
            impurities.push(format!("{shown}: {what}"));
        }
    }

    assert!(
        impurities.is_empty(),
        "dailies-domain must do no I/O and no async (architecture §4.1), but its source has:\n{}",
        impurities.join("\n")
    );
}

/// Every `.rs` file under `dir`, sorted.
fn rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let entries = fs::read_dir(&dir).expect("the source directory should be readable");
        for entry in entries {
            let path = entry
                .expect("the source directory should be readable")
                .path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                files.push(path);
            }
        }
    }
    files.sort();
    files
}

/// Collects each place a syntax tree names a forbidden `std` module or uses `async`.
#[derive(Default)]
struct ImpurityFinder {
    found: Vec<String>,
}

impl<'ast> Visit<'ast> for ImpurityFinder {
    fn visit_path(&mut self, path: &'ast syn::Path) {
        let mut segments = path.segments.iter().map(|segment| &segment.ident);
        if let (Some(root), Some(module)) = (segments.next(), segments.next())
            && root == "std"
            && is_forbidden(module)
        {
            self.found.push(format!("`std::{module}`"));
        }
        visit::visit_path(self, path);
    }

    fn visit_use_tree(&mut self, tree: &'ast UseTree) {
        if let UseTree::Path(path) = tree
            && path.ident == "std"
        {
            for module in first_segments(&path.tree) {
                if is_forbidden(module) {
                    self.found.push(format!("`use std::{module}`"));
                }
            }
        }
        visit::visit_use_tree(self, tree);
    }

    fn visit_signature(&mut self, signature: &'ast Signature) {
        if signature.asyncness.is_some() {
            self.found.push(format!("`async fn {}`", signature.ident));
        }
        visit::visit_signature(self, signature);
    }

    fn visit_expr_closure(&mut self, closure: &'ast ExprClosure) {
        if closure.asyncness.is_some() {
            self.found.push("an async closure".to_owned());
        }
        visit::visit_expr_closure(self, closure);
    }

    fn visit_expr_async(&mut self, block: &'ast ExprAsync) {
        self.found.push("an async block".to_owned());
        visit::visit_expr_async(self, block);
    }

    fn visit_expr_await(&mut self, expr: &'ast ExprAwait) {
        self.found.push("`.await`".to_owned());
        visit::visit_expr_await(self, expr);
    }
}

fn is_forbidden(module: &Ident) -> bool {
    FORBIDDEN_STD_MODULES.iter().any(|name| module == name)
}

/// The first segment of each path a `use` tree imports: `fs` and `collections` for
/// `{fs, collections::BTreeMap}`.
fn first_segments(tree: &UseTree) -> Vec<&Ident> {
    match tree {
        UseTree::Path(path) => vec![&path.ident],
        UseTree::Name(name) => vec![&name.ident],
        UseTree::Rename(rename) => vec![&rename.ident],
        UseTree::Glob(_) => Vec::new(),
        UseTree::Group(group) => group.items.iter().flat_map(first_segments).collect(),
    }
}
