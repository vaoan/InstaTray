// Compiles the windows (ui/app.slint) with their English bundled in: the English tables (lang/en/*.tsv, shared
// with the back) become a gettext catalog in OUT_DIR, which Slint embeds for the @tr("…")
// strings the .slint files use. Spanish is the source language, so it needs no catalog. Texts with placeholders
// (%s, %d) are never written with @tr: Rust fills them in (lang::f) and passes the result as a property.
use std::fmt::Write as _;
use std::{env, fs, path::Path};

// lang_tables() / lang_lines(): the tables as shared's build.rs reads them (a Spanish text twice fails the build;
// both files are watched for changes)
include!("../shared/lang_tables.rs");

fn main() {
    let mut po = String::from("msgid \"\"\nmsgstr \"\"\n\"Content-Type: text/plain; charset=UTF-8\\n\"\n\n");
    for text in lang_tables() {
        for (es, en) in lang_lines(&text) {
            _ = write!(po, "msgid \"{}\"\nmsgstr \"{}\"\n\n", quote(es), quote(en));
        }
    }
    let out = Path::new(&env::var("OUT_DIR").unwrap()).join("translations");
    let dir = out.join("en").join("LC_MESSAGES");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join(format!("{}.po", env::var("CARGO_PKG_NAME").unwrap())), po).unwrap();

    // A Slint warning fails the build, as clippy's do (-D warnings): otherwise cargo only shows it and test.sh passes.
    // slint-build reads this variable from its own process, the build script.
    env::set_var("SLINT_COMPILER_DENY_WARNINGS", "1");
    let config = slint_build::CompilerConfiguration::new()
        .with_bundled_translations(out)
        .with_default_translation_context(slint_build::DefaultTranslationContext::None)
        // element names for the UI tests' searches (ui_tests.rs), in debug builds only: release stays lean
        .with_debug_info(env::var("PROFILE").as_deref() == Ok("debug"));
    slint_build::compile_with_config("ui/app.slint", config).expect("Slint build failed");
}

/// A table cell (\n and \t escaped already) as a .po string.
fn quote(s: &str) -> String {
    s.replace('\\', "\\\\").replace("\\\\n", "\\n").replace("\\\\t", "\\t").replace('"', "\\\"")
}
