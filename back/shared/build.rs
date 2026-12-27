// Concatenates the English tables (lang/en/*.tsv, read by lang_tables.rs, which the window's build.rs shares) into
// OUT_DIR/en.tsv, which lang.rs embeds: one binary, nothing to find at run time.
use std::{env, fs, path::Path};

include!("lang_tables.rs");

fn main() {
    let mut all = String::new();
    for text in lang_tables() {
        all.push_str(&text);
        if !all.ends_with('\n') {
            all.push('\n');
        }
    }
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("en.tsv"), all).unwrap();
}
