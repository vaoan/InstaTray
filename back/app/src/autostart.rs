//! "Abrir al iniciar sesión" (Ajustes): whether the system opens InstaTray at login, and from which copy.
//! Windows: a shortcut in the Startup folder (what install.ps1 creates); entries left by
//! other copies are found in that folder and in the registry's Run key. macOS: a LaunchAgent that opens the .app.
//! Turning it on leaves exactly one entry, for the copy that is running; off removes every entry.
//! The parsing is pure (tested); only current/set touch the system.

use crate::platform;
use crate::proc;
use crate::replies::{AutostartState as State, AutostartStatus as Status};
use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// What kind of login entry, and what its `id` names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// A shortcut in the Startup folder; id = the .lnk file.
    Lnk,
    /// A value of the registry's Run key; id = its name.
    Run,
    /// A LaunchAgent; id = the plist file.
    Agent,
}

impl Kind {
    /// The first field of a `windows_list_command` line.
    fn parse(tag: &str) -> Option<Kind> {
        match tag {
            "lnk" => Some(Kind::Lnk),
            "run" => Some(Kind::Run),
            _ => None,
        }
    }
}

/// One login entry that opens InstaTray: its kind, what names it, and the command it runs.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Entry {
    kind: Kind,
    id: String,
    command: String,
}

/// The Run key under the user's hive (`reg` names it HKCU\…, PowerShell HKCU:\…).
macro_rules! run_path {
    () => {
        "Software\\Microsoft\\Windows\\CurrentVersion\\Run"
    };
}
const RUN_KEY: &str = concat!("HKCU\\", run_path!());
/// The LaunchAgent's label; its file is "<label>.plist".
const LABEL: &str = "local.instatray";

// ---------------------------------------------------------------- pure

/// Prints "lnk<TAB>file<TAB>target arguments" per Startup shortcut and "run<TAB>name<TAB>command" per Run value.
fn windows_list_command() -> Vec<String> {
    platform::powershell(concat!(
        "[Console]::OutputEncoding = [Text.Encoding]::UTF8; $ErrorActionPreference = 'SilentlyContinue'; \
         $sh = New-Object -ComObject WScript.Shell; \
         Get-ChildItem ([Environment]::GetFolderPath('Startup')) -Filter *.lnk | ForEach-Object { \
         $s = $sh.CreateShortcut($_.FullName); \"lnk`t$($_.FullName)`t$($s.TargetPath) $($s.Arguments)\" }; \
         $k = Get-ItemProperty 'HKCU:\\",
        run_path!(),
        "'; \
         if ($k) { $k.PSObject.Properties | Where-Object { $_.Name -notlike 'PS*' } | ForEach-Object { \
         \"run`t$($_.Name)`t$($_.Value)\" } }",
    ))
}

/// Creates the Startup shortcut (`platform::STARTUP_LNK`) from the `IT_EXE` / `IT_ICO` environment variables (no
/// quoting issues).
fn windows_create_command() -> Vec<String> {
    platform::powershell(&format!(
        "$s = (New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path \
         ([Environment]::GetFolderPath('Startup')) '{}')); $s.TargetPath = $env:IT_EXE; $s.Arguments = ''; \
         $s.WorkingDirectory = (Split-Path $env:IT_EXE); \
         if (Test-Path $env:IT_ICO) {{ $s.IconLocation = $env:IT_ICO }}; $s.Save()",
        platform::STARTUP_LNK
    ))
}

/// Whether an entry's command opens InstaTray: the back's exe, or the jar of an older copy.
fn opens_instatray(command: &str) -> bool {
    let c = command.to_lowercase();
    c.contains("instatray.jar") || c.contains(&platform::BACK_EXE.to_lowercase())
}

/// The entries of `windows_list_command`'s output that open InstaTray.
fn parse_windows(output: &str) -> Vec<Entry> {
    output
        .lines()
        .filter_map(|line| {
            let f: Vec<&str> = line.splitn(3, '\t').collect();
            if f.len() < 3 || !opens_instatray(f[2]) {
                return None;
            }
            Some(Entry { kind: Kind::parse(f[0])?, id: f[1].into(), command: f[2].trim().into() })
        })
        .collect()
}

/// The LaunchAgent that opens the app at login.
fn agent_plist(app: &str) -> String {
    let path = app.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <!DOCTYPE plist PUBLIC \"-//Apple//DTD PLIST 1.0//EN\" \"http://www.apple.com/DTDs/PropertyList-1.0.dtd\">\n\
         <plist version=\"1.0\">\n\
         <dict>\n  <key>Label</key><string>{LABEL}</string>\n  <key>ProgramArguments</key>\n  \
         <array><string>/usr/bin/open</string><string>{path}</string></array>\n  <key>RunAtLoad</key><true/>\n\
         </dict>\n</plist>\n"
    )
}

/// The .app an `agent_plist` opens; None when the file isn't one of ours.
fn agent_app(plist: &str) -> Option<String> {
    static R: OnceLock<Regex> = OnceLock::new();
    let r = R.get_or_init(|| Regex::new(r"<string>([^<]*\.app)/?</string>").unwrap());
    r.captures(plist).map(|c| c[1].replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&"))
}

/// The InstaTray.app that holds a file of its bundle (…/InstaTray.app/Contents/MacOS/x); None otherwise.
fn app_of(file: &Path) -> Option<PathBuf> {
    let app = file.parent()?.parent()?.parent()?;
    app.file_name()?.to_string_lossy().ends_with(".app").then(|| app.to_path_buf())
}

/// What to show of an entry: the exe, jar (or .app) it opens.
fn target(command: &str) -> String {
    static R: OnceLock<Regex> = OnceLock::new();
    let exe = platform::BACK_EXE.to_ascii_lowercase();
    // the program is InstaTray itself: what follows are only arguments (2.0.0's installer left the Java version's
    // "-jar …InstaTray.jar" in the shortcut it rewrote, and the entry was read as another copy's)
    if let Some(i) = command.to_ascii_lowercase().find(&exe) {
        return command[..i + exe.len()].trim_start_matches('"').trim().to_string();
    }
    let r = R.get_or_init(|| Regex::new(r#"(?i)([^"]*instatray\.(?:jar|exe))"#).unwrap());
    let Some(found) = r.captures_iter(command).last().map(|c| c[1].trim().to_string()) else {
        return command.to_string();
    };
    // the last match: the target may be quoted before it
    match found.to_lowercase().rfind("-jar ") {
        Some(i) => found[i + 5..].trim().to_string(),
        None => found,
    }
}

/// mine: what an entry for the running copy contains (the exe's path on Windows, the .app's on macOS).
/// ON only when every entry is for this copy; any entry for another copy makes it OTHER.
fn status(entries: &[Entry], mine: Option<&str>, windows: bool) -> Status {
    let Some(mine) = mine else { return Status::of(State::UNAVAILABLE) };
    if entries.is_empty() {
        return Status::of(State::OFF);
    }
    for e in entries {
        let t = target(&e.command);
        if !same(&t, mine, windows) {
            return Status { state: State::OTHER, other: t };
        }
    }
    Status::of(State::ON)
}

fn same(a: &str, b: &str, windows: bool) -> bool {
    if !windows {
        return a == b;
    }
    a.replace('/', "\\").eq_ignore_ascii_case(&b.replace('/', "\\"))
}

// ---------------------------------------------------------------- the system

/// What identifies this copy in an entry; None when it can't be opened at login (not inside an InstaTray.app on
/// macOS, e.g. a cargo build).
fn mine() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    if platform::WINDOWS {
        return Some(exe.to_string_lossy().into_owned());
    }
    app_of(&exe).map(|a| a.to_string_lossy().into_owned())
}

fn agent_file() -> PathBuf {
    platform::launch_agents_dir(platform::home()).join(format!("{LABEL}.plist"))
}

fn entries() -> Vec<Entry> {
    if platform::WINDOWS {
        return proc::run(&windows_list_command(), &[]).map_or_else(|_| Vec::new(), |o| parse_windows(&o.text));
    }
    let agent = agent_file();
    let Ok(text) = std::fs::read_to_string(&agent) else { return Vec::new() };
    match agent_app(&text) {
        Some(app) => vec![Entry { kind: Kind::Agent, id: agent.to_string_lossy().into(), command: app }],
        None => Vec::new(),
    }
}

/// Slow on Windows (PowerShell): never on a thread that must answer quickly.
pub fn current() -> Status {
    status(&entries(), mine().as_deref(), platform::WINDOWS)
}

/// On: removes every entry and creates the one for this copy. Off: removes every entry. Returns the new status.
pub fn set(on: bool) -> Status {
    let Some(mine) = mine() else { return Status::of(State::UNAVAILABLE) };
    for e in entries() {
        if e.kind == Kind::Run {
            log_failed(
                &format!("removing the Run value {}", e.id),
                ran(&platform::reg_delete_value(RUN_KEY, &e.id), &[]),
            );
        } else {
            log_failed(&format!("removing {}", e.id), std::fs::remove_file(&e.id));
        }
    }
    if on && platform::WINDOWS {
        let ico = Path::new(&mine).with_file_name(platform::ICON_FILE);
        let env =
            vec![("IT_EXE".to_string(), mine.clone()), ("IT_ICO".to_string(), ico.to_string_lossy().into_owned())];
        log_failed("creating the Startup shortcut", ran(&windows_create_command(), &env));
    } else if on {
        let f = agent_file();
        let written =
            f.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&f, agent_plist(&mine)));
        log_failed(&format!("writing {}", f.display()), written);
    }
    current() // what is really there
}

/// A command run to its end: an error unless it exited 0 (its words in the error).
fn ran(cmd: &[String], env: &[(String, String)]) -> std::io::Result<()> {
    let out = proc::run(cmd, env)?;
    if out.ok() {
        Ok(())
    } else {
        Err(std::io::Error::other(format!("exit {}: {}", out.exit, out.text.trim())))
    }
}

/// The system said no: the log says what and why (the status Ajustes shows is read again anyway).
fn log_failed(what: &str, result: std::io::Result<()>) {
    if let Err(e) = result {
        crate::log::write(format!("ERROR login entry: {what}: {e}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_entries() {
        let out = "lnk\tC:\\S\\InstaTray.lnk\tC:\\Java\\javaw.exe -jar \"C:\\Old\\InstaTray.jar\"\r\n\
                   run\tOther\tC:\\x.exe\r\nrun\tIT\t\"C:\\New\\instatray.exe\"\r\njunk\n";
        let e = parse_windows(out);
        assert_eq!(e.len(), 2);
        assert_eq!((e[0].kind, e[1].kind), (Kind::Lnk, Kind::Run));
        assert_eq!(target(&e[0].command), "C:\\Old\\InstaTray.jar");
        assert_eq!(target(&e[1].command), "C:\\New\\instatray.exe");
        assert_eq!(status(&e, Some("c:/new/InstaTray.exe"), true).state, State::OTHER);
        assert_eq!(status(&e[1..], Some("c:/new/InstaTray.exe"), true).state, State::ON);
        assert_eq!(status(&[], Some("x"), true).state, State::OFF);
        // a shortcut to this copy that kept an older one's arguments is still this copy's
        let kept =
            parse_windows("lnk\tC:\\S\\InstaTray.lnk\tC:\\New\\InstaTray.exe -jar \"C:\\New\\InstaTray.jar\"\r\n");
        assert_eq!(target(&kept[0].command), "C:\\New\\InstaTray.exe");
        assert_eq!(status(&kept, Some("C:\\New\\InstaTray.exe"), true).state, State::ON);
        assert_eq!(status(&e, None, true).state, State::UNAVAILABLE);
        let created = crate::b64::decode(windows_create_command().last().unwrap());
        let units: Vec<u16> = created.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let created = String::from_utf16(&units).unwrap();
        assert!(
            created.contains("'InstaTray.lnk')); $s.TargetPath = $env:IT_EXE") && created.contains("{ $s.IconLocation")
        );
        let encoded = crate::b64::decode(windows_list_command().last().unwrap());
        let units: Vec<u16> = encoded.chunks(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let script = String::from_utf16(&units).unwrap();
        assert!(
            script.contains("Get-ItemProperty 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Run'; if"),
            "{script}"
        );
        assert_eq!(RUN_KEY, "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run");
    }

    #[test]
    fn mac_agent() {
        let p = agent_plist("/Users/me/Applications/A&B/InstaTray.app");
        assert!(p.contains("A&amp;B"));
        assert!(p.contains("<key>Label</key><string>local.instatray</string>"));
        assert_eq!(agent_app(&p).as_deref(), Some("/Users/me/Applications/A&B/InstaTray.app"));
        assert_eq!(agent_app("<string>nothing</string>"), None);
        assert_eq!(
            app_of(Path::new("/Applications/InstaTray.app/Contents/MacOS/instatray")),
            Some(PathBuf::from("/Applications/InstaTray.app"))
        );
        assert_eq!(app_of(Path::new("/tmp/target/debug/instatray")), None);
    }
}
