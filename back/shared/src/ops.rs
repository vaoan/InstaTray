//! The names that cross the channel (PROTOCOL.md): the front's requests (`Op`, a request's "op") and the back's
//! events (`Event`, an event's "ev"). Both sides name them through these, never as free strings.

/// What the front asks (PROTOCOL.md, "Ops"); one per row of its table.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Op {
    State,
    Output,
    Submit,
    AcceptNotice,
    DismissNotice,
    Move,
    Cancel,
    Retry,
    Remove,
    DeleteFiles,
    Redownload,
    CancelAll,
    RemoveFinished,
    Set,
    OpenFolder,
    Reveal,
    Open,
    Copy,
    CheckFiles,
    Inspect,
    ExtractAudio,
    FindResidue,
    DeleteResidue,
    CookieRows,
    Autostart,
    SetAutostart,
    MissingTools,
    InstallTools,
}

impl Op {
    pub const VALUES: [Op; 28] = [
        Op::State,
        Op::Output,
        Op::Submit,
        Op::AcceptNotice,
        Op::DismissNotice,
        Op::Move,
        Op::Cancel,
        Op::Retry,
        Op::Remove,
        Op::DeleteFiles,
        Op::Redownload,
        Op::CancelAll,
        Op::RemoveFinished,
        Op::Set,
        Op::OpenFolder,
        Op::Reveal,
        Op::Open,
        Op::Copy,
        Op::CheckFiles,
        Op::Inspect,
        Op::ExtractAudio,
        Op::FindResidue,
        Op::DeleteResidue,
        Op::CookieRows,
        Op::Autostart,
        Op::SetAutostart,
        Op::MissingTools,
        Op::InstallTools,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Op::State => "state",
            Op::Output => "output",
            Op::Submit => "submit",
            Op::AcceptNotice => "acceptNotice",
            Op::DismissNotice => "dismissNotice",
            Op::Move => "move",
            Op::Cancel => "cancel",
            Op::Retry => "retry",
            Op::Remove => "remove",
            Op::DeleteFiles => "deleteFiles",
            Op::Redownload => "redownload",
            Op::CancelAll => "cancelAll",
            Op::RemoveFinished => "removeFinished",
            Op::Set => "set",
            Op::OpenFolder => "openFolder",
            Op::Reveal => "reveal",
            Op::Open => "open",
            Op::Copy => "copy",
            Op::CheckFiles => "checkFiles",
            Op::Inspect => "inspect",
            Op::ExtractAudio => "extractAudio",
            Op::FindResidue => "findResidue",
            Op::DeleteResidue => "deleteResidue",
            Op::CookieRows => "cookieRows",
            Op::Autostart => "autostart",
            Op::SetAutostart => "setAutostart",
            Op::MissingTools => "missingTools",
            Op::InstallTools => "installTools",
        }
    }

    /// None: an op this back doesn't know (a newer front), answered with an error.
    pub fn parse(name: &str) -> Option<Op> {
        Op::VALUES.into_iter().find(|o| o.name() == name)
    }
}

/// What the back tells the front unasked (PROTOCOL.md, "Lifecycle").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Show the downloads window (build it if needed) and bring it to the front.
    Show,
    /// Exit now.
    Quit,
}

impl Event {
    pub const VALUES: [Event; 2] = [Event::Show, Event::Quit];

    pub fn name(self) -> &'static str {
        match self {
            Event::Show => "show",
            Event::Quit => "quit",
        }
    }

    /// None: an event this front doesn't know (a newer back), ignored.
    pub fn parse(name: &str) -> Option<Event> {
        Event::VALUES.into_iter().find(|e| e.name() == name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// The ops PROTOCOL.md's table names: the backquoted names in the first column of each row.
    fn documented() -> BTreeSet<String> {
        let doc = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../PROTOCOL.md"));
        let table = &doc[doc.find("| op |").unwrap()..];
        let table = &table[..table.find("\n\n").unwrap()];
        table
            .lines()
            .filter_map(|l| l.strip_prefix("| `"))
            .flat_map(|l| l.split(" |").next().unwrap_or("").split(", ").map(|n| n.trim_matches('`').to_string()))
            .collect()
    }

    #[test]
    fn every_op_is_documented_and_every_documented_op_exists() {
        let ours: BTreeSet<String> = Op::VALUES.iter().map(|o| o.name().to_string()).collect();
        assert_eq!(ours, documented());
        for o in Op::VALUES {
            assert_eq!(Op::parse(o.name()), Some(o));
        }
        assert_eq!(Op::parse("dance"), None);
        for e in Event::VALUES {
            assert_eq!(Event::parse(e.name()), Some(e));
        }
        assert_eq!(Event::parse("close"), None);
    }
}
