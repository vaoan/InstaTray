// Compiles the windows (ui/app.slint) with their English bundled in: the English tables (lang/en/*.tsv, shared
// with the back) become a gettext catalog in OUT_DIR, which Slint embeds for the @tr("…")
// strings the .slint files use. Spanish is the source language, so it needs no catalog. Texts with placeholders
// (%s, %d) are never written with @tr: Rust fills them in (lang::f) and passes the result as a property.
use std::collections::HashSet;
use std::fmt::Write as _;
use std::{env, fs, path::Path};

fn main() {
    let tables = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../lang/en");
    println!("cargo:rerun-if-changed={}", tables.display());
    let mut files: Vec<_> = fs::read_dir(&tables).expect("lang/en").flatten().map(|e| e.path()).collect();
    files.sort();
    let mut po = String::from("msgid \"\"\nmsgstr \"\"\n\"Content-Type: text/plain; charset=UTF-8\\n\"\n\n");
    let mut seen = HashSet::new();
    for f in files.iter().filter(|p| p.extension().is_some_and(|e| e == "tsv")) {
        println!("cargo:rerun-if-changed={}", f.display());
        for line in fs::read_to_string(f).expect("tsv").lines() {
            if line.trim().is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((es, en)) = line.split_once('\t') else { continue };
            if seen.insert(es.to_string()) {
                _ = write!(po, "msgid \"{}\"\nmsgstr \"{}\"\n\n", quote(es), quote(en));
            }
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
