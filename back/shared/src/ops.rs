//! The names that cross the channel (PROTOCOL.md): the front's requests (`Op`, a request's "op") and the back's
//! events (`Event`, an event's "ev"). Both sides name them through these, never as free strings.

channel_enum! {
    /// What the front asks (PROTOCOL.md, "Ops"); one per row of its table. `parse` None: an op this back doesn't
    /// know (a newer front), answered with an error.
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub enum Op {
        State = "state",
        Output = "output",
        Submit = "submit",
        SubmitCopied = "submitCopied",
        AcceptNotice = "acceptNotice",
        DismissNotice = "dismissNotice",
        Top = "top",
        Cancel = "cancel",
        Retry = "retry",
        Remove = "remove",
        DeleteFiles = "deleteFiles",
        Redownload = "redownload",
        CancelAll = "cancelAll",
        RemoveFinished = "removeFinished",
        Set = "set",
        OpenFolder = "openFolder",
        Reveal = "reveal",
        Open = "open",
        Copy = "copy",
        CheckFiles = "checkFiles",
        Thumbnail = "thumbnail",
        Inspect = "inspect",
        ExtractAudio = "extractAudio",
        FindResidue = "findResidue",
        DeleteResidue = "deleteResidue",
        CookieRows = "cookieRows",
        Autostart = "autostart",
        SetAutostart = "setAutostart",
        MissingTools = "missingTools",
        InstallTools = "installTools",
    }
}

channel_enum! {
    /// What the back tells the front unasked (PROTOCOL.md, "Lifecycle"). `parse` None: an event this front doesn't
    /// know (a newer back), ignored.
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Event {
        /// Show the downloads window (build it if needed) and bring it to the front.
        Show = "show",
        /// Exit now.
        Quit = "quit",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    /// The ops PROTOCOL.md's table names: the backquoted names in the first column of each row.
    fn documented() -> BTreeSet<String> {
        // a Windows checkout may hold it with CR-LF line ends
        let doc = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../PROTOCOL.md")).replace("\r\n", "\n");
        let table = &doc[doc.find("| op |").unwrap()..];
        let table = &table[..table.find("\n\n").unwrap()];
        table
            .lines()
            .filter_map(|l| l.strip_prefix("| `"))
            .flat_map(|l| l.split(" |").next().unwrap_or("").split(", ").map(|n| n.trim_matches('`').to_string()))
            .collect()
    }

    /// The events PROTOCOL.md's Lifecycle lists: `{"ev":"…"}` in it.
    fn documented_events() -> BTreeSet<String> {
        let doc = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../PROTOCOL.md"));
        doc.split("{\"ev\":\"").skip(1).filter_map(|rest| rest.split('"').next()).map(str::to_string).collect()
    }

    #[test]
    fn every_op_and_event_is_documented_and_every_documented_one_exists() {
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
        let events: BTreeSet<String> = Event::VALUES.iter().map(|e| e.name().to_string()).collect();
        assert_eq!(events, documented_events());
    }
}
