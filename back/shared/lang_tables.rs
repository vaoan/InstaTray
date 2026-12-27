// Reading the English tables (lang/en/*.tsv), shared by two build scripts through include!: back/shared/build.rs
// (embeds them for lang.rs) and back/window/build.rs (makes the Slint catalog). Lines as lang.rs `parse` reads
// them: "spanish<TAB>english", \n and \t escaped, blank lines and # comments skipped.
// The including file imports `std::{fs, path::Path}`.

/// The tables' texts, by file name; tells cargo to build again when the folder or any table changes. Panics when a
/// Spanish text has two lines (in one table or in two): which one wins would depend on the reader.
fn lang_tables() -> Vec<String> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../lang/en");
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

/// The (spanish, english) lines of one table, escapes as written.
fn lang_lines(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).filter_map(|l| l.split_once('\t'))
}
