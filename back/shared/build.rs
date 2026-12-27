// Concatenates the English tables (lang/en/*.tsv; the window's build.rs makes its Slint catalog from the same
// files) into OUT_DIR/en.tsv, which lang.rs embeds: one binary, nothing to find at run time.
use std::{env, fs, path::Path};

fn main() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../lang/en");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut files: Vec<_> = fs::read_dir(&dir).expect("lang/en").flatten().map(|e| e.path()).collect();
    files.sort();
    let mut all = String::new();
    for f in files.iter().filter(|p| p.extension().is_some_and(|e| e == "tsv")) {
        println!("cargo:rerun-if-changed={}", f.display());
        all.push_str(&fs::read_to_string(f).expect("tsv"));
        if !all.ends_with('\n') {
            all.push('\n');
        }
    }
    fs::write(Path::new(&env::var("OUT_DIR").unwrap()).join("en.tsv"), all).unwrap();
}
