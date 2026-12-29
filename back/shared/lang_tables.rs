// Reading the English tables (lang/en/*.tsv), shared by two build scripts through include!: back/shared/build.rs
// (embeds them for lang.rs) and back/window/build.rs (makes the Slint catalog). Their lines: lang_lines.rs, which
// lang.rs `parse_lines` reads them with too.
// The including file imports `std::{fs, path::Path}`.

/// The tables' texts, sorted by file name; tells cargo to build again when the folder, any table or the two reading
/// files (this one and `lang_lines.rs`) change. Panics when a Spanish text has two lines (in one table or in two):
/// which one wins would depend on the reader.
fn lang_tables() -> Vec<String> {
    let shared = Path::new(env!("CARGO_MANIFEST_DIR")).join("../shared");
    for reader in ["lang_tables.rs", "lang_lines.rs"] {
        println!("cargo:rerun-if-changed={}", shared.join(reader).display());
    }
    let dir = shared.join("../../lang/en");
    println!("cargo:rerun-if-changed={}", dir.display());
    let mut files: Vec<_> = fs::read_dir(&dir).expect("lang/en").flatten().map(|e| e.path()).collect();
    files.sort();
    let mut texts = Vec::new();
    let mut seen = std::collections::HashMap::new();
    for f in files.iter().filter(|p| p.extension().is_some_and(|e| e == "tsv")) {
        println!("cargo:rerun-if-changed={}", f.display());
        let text = fs::read_to_string(f).expect("tsv");
        let name = f.file_name().unwrap_or_default().to_string_lossy().into_owned();
        for (es, _) in lang_lines(&text) {
            if let Some(first) = seen.insert(es.to_string(), name.clone()) {
                panic!("lang/en: \"{es}\" has a line in {first} and another in {name}: keep one");
            }
        }
        texts.push(text);
    }
    texts
}

include!("lang_lines.rs");
