//! A text the back says about a download or an install, kept as data so whoever shows it words it in the language
//! of the moment: the Spanish template (the key of its English line in lang/en/*.tsv, as `lang::f` takes it) and
//! its arguments. An argument is plain text (a file name, a number, a tool's own words: never translated), a path
//! (shown as `names::path` shows it: "Documentos/…"), or another message (translated too: a failure's reason).
//!
//! The back builds them with `Message::new` and a Spanish literal (`lang_check.rs` finds it as it finds a
//! `lang::f` one), the channel carries them (`wire::message`), jobs.tsv keeps them (jobline.rs), and
//! `text()` words them where they are shown: the window's rows and Ajustes, the back's own notifications and log.

use crate::lang;
use crate::names;
use std::fmt::Display;
use std::path::Path;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Message {
    /// Spanish, with %s / %d placeholders for the arguments; "" = no message.
    pub template: String,
    pub args: Vec<Arg>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Arg {
    /// Shown as it is.
    Text(String),
    /// A file or folder, shown as `names::path` shows it.
    Path(String),
    /// Worded in the same language.
    Message(Message),
}

impl Message {
    /// A Spanish text (or template, with the arguments added after); also a text saved earlier as words (jobs.tsv
    /// before messages had arguments), which `text()` translates if it is a whole table entry, as before.
    pub fn new(es: impl Into<String>) -> Message {
        Message { template: es.into(), args: Vec::new() }
    }

    /// The next argument: plain text, never translated.
    #[must_use]
    pub fn arg(mut self, value: impl Display) -> Message {
        self.args.push(Arg::Text(value.to_string()));
        self
    }

    /// The next argument: a path.
    #[must_use]
    pub fn path(mut self, p: &Path) -> Message {
        self.args.push(Arg::Path(p.to_string_lossy().into_owned()));
        self
    }

    /// The next argument: a message, worded in the same language.
    #[must_use]
    pub fn nested(mut self, m: Message) -> Message {
        self.args.push(Arg::Message(m));
        self
    }

    /// No text at all (blank counts as none).
    pub fn is_empty(&self) -> bool {
        self.template.trim().is_empty()
    }

    /// Exactly this Spanish text, without arguments.
    pub fn is(&self, es: &str) -> bool {
        self.args.is_empty() && self.template == es
    }

    /// In the current language.
    pub fn text(&self) -> String {
        self.text_in(lang::is_english())
    }

    /// In English or in Spanish. Without arguments the template is only translated (a saved text may hold a "%").
    pub fn text_in(&self, english: bool) -> String {
        let template = lang::t_in(&self.template, english);
        if self.args.is_empty() {
            return template;
        }
        let args: Vec<String> = self
            .args
            .iter()
            .map(|a| match a {
                Arg::Text(s) => s.clone(),
                Arg::Path(p) => names::path(Path::new(p)),
                Arg::Message(m) => m.text_in(english),
            })
            .collect();
        let refs: Vec<&dyn Display> = args.iter().map(|a| a as &dyn Display).collect();
        lang::format(&template, &refs)
    }
}

impl From<&str> for Message {
    fn from(es: &str) -> Message {
        Message::new(es)
    }
}

impl From<String> for Message {
    fn from(es: String) -> Message {
        Message::new(es)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_in_either_language() {
        let reason = Message::new("No existe, se borró o es privado");
        let m = Message::new("Falló (%s). Reintento %d/%d en %s").nested(reason.clone()).arg(1).arg(2).arg("30 s");
        assert_eq!(m.text_in(false), "Falló (No existe, se borró o es privado). Reintento 1/2 en 30 s");
        assert_eq!(m.text_in(true), "Failed (It doesn't exist, was deleted or is private). Retry 1/2 in 30 s");
        let saved = Message::new("/tmp/v/x.mp4");
        assert_eq!(
            Message::new("Guardado en %s").path(Path::new("/tmp/v/x.mp4")).text_in(false),
            "Guardado en /tmp/v/x.mp4"
        );
        assert_eq!(saved.text_in(true), "/tmp/v/x.mp4");
        // a text saved as words: translated when it is a whole entry, a "%" in it kept
        assert_eq!(Message::new("No existe, se borró o es privado").text_in(true), reason.text_in(true));
        assert_eq!(Message::new("100% raro %s").text_in(true), "100% raro %s");
        assert!(Message::new("Cancelado").is("Cancelado") && !m.is("Falló (%s). Reintento %d/%d en %s"));
        assert!(Message::default().is_empty() && Message::from("x") == Message::new(String::from("x")));
    }
}
