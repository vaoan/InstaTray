//! The line over the list while searching or with a menu chosen: what the search understood and how many rows of
//! the total it shows. The search itself is the shared query.rs (run by the back); this only words its `parse`.

use instatray_shared::lang::{self, t};
use instatray_shared::names;
use instatray_shared::query::{parse, Menus, Parsed, Since};

/// Whether the search box or a menu leaves rows out.
pub fn narrows(text: &str, menus: &Menus) -> bool {
    !parse(text).is_empty() || *menus != Menus::default()
}

/// "" when nothing narrows the list; shown: the rows the chip lists.
pub fn summary_line(text: &str, menus: &Menus, shown: usize, total: usize) -> String {
    if narrows(text, menus) {
        summary(&parse(text), shown, total)
    } else {
        String::new()
    }
}

/// "YouTube o TikTok · hoy · borrados · «pan» · sin «gato» — 3 de 120", in the current language.
fn summary(p: &Parsed, shown: usize, total: usize) -> String {
    let mut parts: Vec<String> = Vec::new();
    if !p.sites.is_empty() {
        let names: Vec<String> = p.sites.iter().map(|s| names::display(*s)).collect();
        parts.push(names.join(&t(" o ")));
    }
    for a in &p.authors {
        parts.push(format!("@{a}"));
    }
    match p.since {
        Some(Since::Today) => parts.push(t("hoy")),
        Some(Since::Yesterday) => parts.push(t("ayer")),
        Some(Since::Week) => parts.push(t("últimos 7 días")),
        Some(Since::Month) => parts.push(t("últimos 30 días")),
        Some(Since::Year) => parts.push(t("último año")),
        None => {}
    }
    if p.missing {
        parts.push(t("video borrado"));
    }
    for w in &p.words {
        parts.push(format!("«{w}»"));
    }
    for w in &p.excluded {
        parts.push(lang::f("sin «%s»", &[w]));
    }
    let count = lang::f("%d de %d", &[&shown, &total]);
    if parts.is_empty() {
        count // only the menus: they show what they chose
    } else {
        format!("{} — {count}", parts.join(" · "))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use instatray_engine::Site;

    #[test]
    fn says_what_the_search_understood() {
        let _lang = crate::LANG.lock().unwrap();
        crate::look::set_english(false);
        let none = Menus::default();
        assert_eq!(summary_line(" ", &none, 6, 6), "");
        assert_eq!(summary_line("", &none, 6, 6), "");
        let s1 = summary_line("pan", &none, 1, 6);
        assert!(s1.contains("«pan»") && s1.ends_with("1 de 6"), "{s1}");
        let s2 = summary_line("youtube tiktok hoy -gato", &none, 2, 6);
        assert!(s2.starts_with("YouTube o TikTok · hoy · sin «gato»"), "{s2}");
        assert!(summary_line("@horse youtube", &none, 1, 5).starts_with("YouTube · @horse"));
        let x = Menus { site: Some(Site::X), author: String::new() };
        let line = summary_line("", &x, 2, 5);
        assert!(line.ends_with("2 de 5") && !line.contains('—'), "{line}");
        assert_eq!(summary_line("ayer semana borrados", &none, 0, 1), "últimos 7 días · video borrado — 0 de 1");
    }
}
