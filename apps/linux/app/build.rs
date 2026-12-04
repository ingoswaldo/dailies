//! Compiles the Blueprint templates to `.ui` files, makes `style.css` and `style-dark.css`
//! from the colour tokens (ADR-0011), with the app's own rules (`src/ui/style/rules.css`)
//! after the light ones, and bundles them into the app's `GResource` (ADR-0017).
//! libadwaita loads both stylesheets from the resource base path by itself, the dark one
//! on top while the system is dark. The terminals' and the diff's colours, which VTE and
//! text tags take from code rather than CSS, go to `terminal_colours.rs` and
//! `diff_colours.rs`.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::{env, fs};

use serde_json::Value;

/// Every Blueprint template, relative to `src/ui`. A new `.blp` goes here and into
/// `data/resources.gresource.xml`.
const BLUEPRINTS: &[&str] = &[
    "add_project/add_project_dialog.blp",
    "add_project/project_preview.blp",
    "changes/changed_file_row.blp",
    "changes/changes_tab.blp",
    "cut/cut_dialog.blp",
    "environment/database_card.blp",
    "environment/environment_status_bar.blp",
    "environment/env_values_card.blp",
    "environment/environment_tab.blp",
    "environment/process_row.blp",
    "environment/setup_card.blp",
    "home/home.blp",
    "home/home_session_row.blp",
    "home/needs_input_notice.blp",
    "home/project_card.blp",
    "keep/keep_dialog.blp",
    "new_session/new_session_dialog.blp",
    "session/agent_tab.blp",
    "session/create_pull_request_dialog.blp",
    "session/session_screen.blp",
    "session/session_summary_card.blp",
    "settings/agent_definition_row.blp",
    "settings/agent_form_dialog.blp",
    "settings/agents_group.blp",
    "settings/argument_row.blp",
    "settings/settings_dialog.blp",
    "sidebar/sidebar.blp",
    "sidebar/sidebar_row.blp",
    "window/window.blp",
];

const TOKENS: &str = "../../../design/color.tokens.json";

/// The app's own rules, in the tokens' named colours, so the dark ones turn them dark.
const RULES: &str = "src/ui/style/rules.css";

/// The tokens a session terminal is drawn in, as the macOS app's: its background, its
/// text and cursor, and selected text.
const TERMINAL_TOKENS: [(&str, &str); 4] = [
    ("background", "surface.terminal"),
    ("foreground", "text.soft"),
    ("highlight", "surface.selected"),
    ("highlight_text", "text.selected"),
];

/// The tokens the Changes tab's diff is drawn in, as the macOS app's: added and removed
/// lines and their marks, hunk headers, line numbers and unchanged lines.
const DIFF_TOKENS: [(&str, &str); 10] = [
    ("added_background", "diff.added-background"),
    ("added_text", "diff.added-text"),
    ("added_mark", "signal.success"),
    ("removed_mark", "signal.danger"),
    ("removed_background", "diff.removed-background"),
    ("removed_text", "diff.removed-text"),
    ("hunk_background", "diff.hunk-background"),
    ("hunk_text", "signal.info-text"),
    ("line_number", "text.line-number"),
    ("context_text", "text.code"),
];

fn main() {
    let out_dir = PathBuf::from(env::var_os("OUT_DIR").expect("cargo sets OUT_DIR"));
    compile_blueprints(&out_dir.join("ui"));
    write_styles(&out_dir);
    let out = out_dir.to_str().expect("OUT_DIR is UTF-8");
    glib_build_tools::compile_resources(
        &[out, "data"],
        "data/resources.gresource.xml",
        "dailies.gresource",
    );
}

fn compile_blueprints(out: &Path) {
    let inputs: Vec<String> = BLUEPRINTS
        .iter()
        .map(|blueprint| format!("src/ui/{blueprint}"))
        .collect();
    for input in &inputs {
        println!("cargo:rerun-if-changed={input}");
    }
    fs::create_dir_all(out).expect("the Blueprint output folder can be made");
    let status = Command::new("blueprint-compiler")
        .arg("batch-compile")
        .arg(out)
        .arg("src/ui")
        .args(&inputs)
        .status()
        .unwrap_or_else(|error| {
            panic!(
                "could not run blueprint-compiler ({error}); install it, on Ubuntu with \
                 `sudo apt install blueprint-compiler`"
            )
        });
    assert!(status.success(), "blueprint-compiler failed: {status}");
}

/// `style.css` with the light colours and `style-dark.css` with the dark ones, each
/// token a named colour (`@dailies_accent_fill`) and the accent set from them.
fn write_styles(out: &Path) {
    println!("cargo:rerun-if-changed={TOKENS}");
    println!("cargo:rerun-if-changed={RULES}");
    let text = fs::read_to_string(TOKENS).expect("design/color.tokens.json can be read");
    let tokens: Value = serde_json::from_str(&text).expect("the colour tokens are JSON");
    let rules = fs::read_to_string(RULES).expect("src/ui/style/rules.css can be read");
    let mut flat = BTreeMap::new();
    flatten(&tokens, "", &mut flat);
    let light = stylesheet(&flat, Mode::Light) + "\n" + &rules;
    fs::write(out.join("style.css"), light).expect("the stylesheet can be written");
    fs::write(out.join("style-dark.css"), stylesheet(&flat, Mode::Dark))
        .expect("the stylesheet can be written");
    fs::write(
        out.join("terminal_colours.rs"),
        colour_consts(&flat, "TerminalColours", &TERMINAL_TOKENS),
    )
    .expect("the terminal colours can be written");
    fs::write(
        out.join("diff_colours.rs"),
        colour_consts(&flat, "DiffColours", &DIFF_TOKENS),
    )
    .expect("the diff colours can be written");
}

/// `LIGHT` and `DARK`, each a `kind` of CSS colours with a field per one of `fields`, for
/// the widget that defines `kind`.
fn colour_consts(tokens: &BTreeMap<String, Token>, kind: &str, fields: &[(&str, &str)]) -> String {
    let mut code =
        String::from("// Made by build.rs from design/color.tokens.json (ADR-0011); don't edit.\n");
    for (name, mode) in [("LIGHT", Mode::Light), ("DARK", Mode::Dark)] {
        let _ = writeln!(code, "pub const {name}: {kind} = {kind} {{");
        for (field, token) in fields {
            let _ = writeln!(code, "    {field}: {:?},", resolve(tokens, token, mode));
        }
        code.push_str("};\n");
    }
    code
}

#[derive(Debug, Clone, Copy)]
enum Mode {
    Light,
    Dark,
}

/// A token's dark value and its light one, each a hex colour or a `{group.name}` alias.
#[derive(Debug)]
struct Token {
    dark: String,
    light: Option<String>,
}

/// Collects every token under `node` by its dotted path.
fn flatten(node: &Value, path: &str, tokens: &mut BTreeMap<String, Token>) {
    let Value::Object(map) = node else { return };
    if let Some(value) = map.get("$value") {
        let light = map
            .get("$extensions")
            .and_then(|extensions| extensions.get("dailies.modes"))
            .and_then(|modes| modes.get("light"))
            .map(colour);
        tokens.insert(
            path.to_owned(),
            Token {
                dark: colour(value),
                light,
            },
        );
        return;
    }
    for (key, child) in map {
        if key.starts_with('$') {
            continue;
        }
        let child_path = if path.is_empty() {
            key.clone()
        } else {
            format!("{path}.{key}")
        };
        flatten(child, &child_path, tokens);
    }
}

/// A colour as CSS (its hex value, or `rgba()` when it is translucent), or its alias as
/// written.
fn colour(value: &Value) -> String {
    match value {
        Value::String(alias) => alias.clone(),
        Value::Object(map) => {
            let alpha = map.get("alpha").and_then(Value::as_f64);
            let hex = map.get("hex").and_then(Value::as_str);
            if let (None, Some(hex)) = (alpha, hex) {
                hex.to_owned()
            } else {
                let [red, green, blue] = components(value);
                format!("rgba({red}, {green}, {blue}, {})", alpha.unwrap_or(1.0))
            }
        }
        _ => panic!("a colour token is a colour or an alias: {value}"),
    }
}

/// A colour's sRGB components, from 0 to 255.
fn components(value: &Value) -> [u8; 3] {
    let components: Vec<u8> = value
        .get("components")
        .and_then(Value::as_array)
        .expect("a colour token has components")
        .iter()
        .map(|component| {
            let component = component.as_f64().expect("a component is a number");
            // Between 0 and 1, so the cast can't truncate or wrap.
            #[expect(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let byte = (component.clamp(0.0, 1.0) * 255.0).round() as u8;
            byte
        })
        .collect();
    components
        .try_into()
        .expect("a colour token has three components")
}

/// The token at `path` in `mode`, its aliases followed.
fn resolve(tokens: &BTreeMap<String, Token>, path: &str, mode: Mode) -> String {
    let token = tokens
        .get(path)
        .unwrap_or_else(|| panic!("no colour token {path}"));
    let value = match mode {
        Mode::Light => token.light.as_ref().unwrap_or(&token.dark),
        Mode::Dark => &token.dark,
    };
    match value
        .strip_prefix('{')
        .and_then(|alias| alias.strip_suffix('}'))
    {
        Some(alias) => resolve(tokens, alias, mode),
        None => value.clone(),
    }
}

/// `accent.fill` → `dailies_accent_fill`.
fn css_name(path: &str) -> String {
    format!("dailies_{}", path.replace(['.', '-'], "_"))
}

fn stylesheet(tokens: &BTreeMap<String, Token>, mode: Mode) -> String {
    let mut css = String::from(
        "/* Made by build.rs from design/color.tokens.json (ADR-0011); don't edit. */\n",
    );
    for path in tokens.keys() {
        let _ = writeln!(
            css,
            "@define-color {} {};",
            css_name(path),
            resolve(tokens, path, mode)
        );
    }
    // libadwaita's accent: amber fills with dark text on them, and amber text.
    for (adwaita, token) in [
        ("accent_bg_color", "accent.fill"),
        ("accent_fg_color", "accent.on-fill"),
        ("accent_color", "accent.text"),
    ] {
        let _ = writeln!(
            css,
            "@define-color {adwaita} {};",
            resolve(tokens, token, mode)
        );
    }
    css
}
