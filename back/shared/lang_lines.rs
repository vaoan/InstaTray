// One line format for the English tables (lang/en/*.tsv), included (include!) by lang_tables.rs (the build scripts)
// and src/lang.rs (`parse`): "spanish<TAB>english", \n and \t escaped, blank lines and # comments skipped.

/// The (spanish, english) lines of one table, escapes as written.
fn lang_lines(text: &str) -> impl Iterator<Item = (&str, &str)> {
    text.lines().filter(|l| !l.trim().is_empty() && !l.starts_with('#')).filter_map(|l| l.split_once('\t'))
}
