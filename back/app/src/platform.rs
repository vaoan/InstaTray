//! What differs between macOS and Windows: folders, where the download tools live, the commands that open things
//! or install them. What decides between the systems takes the OS (and the environment) as an argument where it
//! can, so both sides are testable on either system; the no-argument shortcuts use the running OS. Which tool
//! comes from where (winget ids, the venv, pip) is toolsetup's.

use crate::proc::strings;
use std::collections::HashMap;
use std::env;
use std::path::{Path, PathBuf};

pub use instatray_shared::paths::{home, WINDOWS};

/// The app's name: its folders, the tray's first tooltip, the title of its notifications.
pub const APP_NAME: &str = "InstaTray";
/// Windows: the back's program (= windows/common.ps1 `$backExe`).
pub const BACK_EXE: &str = "InstaTray.exe";
/// Windows: the installed name of the front's program (= windows/common.ps1 `$windowExe`).
pub const WINDOW_EXE: &str = "InstaTrayWindow.exe";
/// Windows: the app's icon next to the programs (= windows/common.ps1 `$iconFile`).
pub const ICON_FILE: &str = "InstaTray.ico";
/// Windows: the shortcut in the Startup folder that opens the app at login (= windows/common.ps1's Startup
/// shortcut).
pub const STARTUP_LNK: &str = "InstaTray.lnk";

pub fn env_map() -> HashMap<String, String> {
    env::vars().collect()
}

/// A file of the macOS bundle: Contents/Resources/<name>, next to Contents/MacOS/<this program>.
pub fn bundle_resource(name: &str) -> Option<PathBuf> {
    Some(env::current_exe().ok()?.parent()?.join("..").join("Resources").join(name))
}

/// The program of an app inside the macOS bundle: Contents/Helpers/<name>.app/Contents/MacOS/<name>.
pub fn bundle_helper(name: &str) -> Option<PathBuf> {
    let contents = env::current_exe().ok()?.parent()?.parent()?.to_path_buf();
    Some(helper_in(&contents, name))
}

fn helper_in(contents: &Path, name: &str) -> PathBuf {
    contents.join("Helpers").join(format!("{name}.app")).join("Contents").join("MacOS").join(name)
}

// ---------------------------------------------------------------- folders

/// Settings, history, log: ~/Library/Application Support/InstaTray or %APPDATA%\InstaTray.
fn state_dir_for(windows: bool, home: &Path, env: &HashMap<String, String>) -> PathBuf {
    if !windows {
        return home.join("Library").join("Application Support").join(APP_NAME);
    }
    env.get("APPDATA").map_or_else(|| home.join("AppData").join("Roaming"), PathBuf::from).join(APP_NAME)
}

pub fn state_dir() -> PathBuf {
    state_dir_for(WINDOWS, home(), &env_map())
}

/// Windows: %LOCALAPPDATA% (winget's links and packages, the Python installs).
fn local_app_data(home: &Path, env: &HashMap<String, String>) -> PathBuf {
    env.get("LOCALAPPDATA").map_or_else(|| home.join("AppData").join("Local"), PathBuf::from)
}

/// Windows: winget's own folder under %LOCALAPPDATA% (its links and portable packages).
fn winget_dir(local: &Path) -> PathBuf {
    local.join("Microsoft").join("WinGet")
}

/// Windows: winget.exe, an app-execution alias under WindowsApps (a link that ordinary file checks may not see).
pub fn winget_alias() -> PathBuf {
    local_app_data(home(), &env_map()).join("Microsoft").join("WindowsApps").join("winget.exe")
}

/// Windows only: %LOCALAPPDATA%\InstaTray (the tools venv lives in "tools").
fn local_dir(windows: bool, home: &Path, env: &HashMap<String, String>) -> Option<PathBuf> {
    windows.then(|| local_app_data(home, env).join(APP_NAME))
}

/// The venv holding yt-dlp and gallery-dl on Windows; None on macOS.
fn venv_for(windows: bool, home: &Path, env: &HashMap<String, String>) -> Option<PathBuf> {
    local_dir(windows, home, env).map(|l| l.join("tools"))
}

pub fn venv() -> Option<PathBuf> {
    venv_for(WINDOWS, home(), &env_map())
}

/// The registry value that holds the Downloads folder (Windows lets the user move it to another drive).
fn downloads_query() -> Vec<String> {
    strings(&[
        "reg",
        "query",
        "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\User Shell Folders",
        "/v",
        "{374DE290-123F-4565-9164-39C4925E467B}",
    ])
}

/// `reg query` prints "{374DE290-…}    `REG_EXPAND_SZ`    %USERPROFILE%\Downloads" (or a full path). The folder
/// with its %VARIABLES% replaced; None when the value isn't there.
fn parse_windows_downloads(reg_output: &str, env: &HashMap<String, String>) -> Option<String> {
    for line in reg_output.lines() {
        let (pos, skip) = match line.find("REG_EXPAND_SZ") {
            Some(p) => (p, "REG_EXPAND_SZ".len()),
            None => match line.find("REG_SZ") {
                Some(p) => (p, "REG_SZ".len()),
                None => continue,
            },
        };
        if !line.trim().starts_with("{374DE290") {
            continue;
        }
        let mut value = line[pos + skip..].trim().to_string();
        for (k, v) in env {
            value = replace_ignore_case(&value, &format!("%{k}%"), v);
        }
        return if value.is_empty() || value.contains('%') { None } else { Some(value) };
    }
    None
}

fn replace_ignore_case(haystack: &str, needle: &str, with: &str) -> String {
    let lower = haystack.to_lowercase();
    let n = needle.to_lowercase();
    if n.is_empty() || lower.len() != haystack.len() {
        return haystack.replace(needle, with);
    }
    let mut out = String::new();
    let mut i = 0;
    while let Some(found) = lower[i..].find(&n) {
        out.push_str(&haystack[i..i + found]);
        out.push_str(with);
        i += found + n.len();
    }
    out.push_str(&haystack[i..]);
    out
}

/// Where the browser saves the cookie exports: ~/Downloads, or wherever Windows says Downloads is.
pub fn downloads_dir() -> PathBuf {
    let fallback = home().join("Downloads");
    if !WINDOWS {
        return fallback;
    }
    if let Ok(out) = crate::proc::run(&downloads_query(), &[]) {
        if out.ok() {
            if let Some(dir) = parse_windows_downloads(&out.text, &env_map()) {
                if Path::new(&dir).is_dir() {
                    return PathBuf::from(dir);
                }
            }
        }
    }
    fallback
}

/// macOS: the home folders the system guards (TCC): this app may create and delete files there by exact path,
/// but not list them, nor hand them to a sandboxed player.
const GUARDED_HOME_FOLDERS: [&str; 3] = ["Documents", "Desktop", "Downloads"];
/// Home folders other apps write into too: never searched for leftovers.
pub const SHARED_HOME_FOLDERS: [&str; 5] =
    [GUARDED_HOME_FOLDERS[0], GUARDED_HOME_FOLDERS[1], GUARDED_HOME_FOLDERS[2], "Movies", "Library"];

/// The hidden folder of "Ver"'s hard links, in ~/Movies (which QuickTime may read on its own).
pub fn play_dir_in(home: &Path) -> PathBuf {
    home.join("Movies").join(".InstaTray-play")
}

/// Whether a video must be handed to the player through a "Ver" link: macOS, inside a guarded home folder.
pub fn needs_play_link(windows: bool, home: &Path, file: &Path) -> bool {
    !windows && GUARDED_HOME_FOLDERS.iter().any(|d| file.starts_with(home.join(d)))
}

// ---------------------------------------------------------------- the front's program

/// The front's program, in `dir` (the back's own folder), in the order to look for it: on Windows the installed
/// name (install.ps1 copies it next to InstaTray.exe), then cargo's; on macOS Contents/MacOS/, as cargo names it.
pub fn window_exes(dir: &Path, windows: bool) -> Vec<PathBuf> {
    if windows {
        vec![dir.join(WINDOW_EXE), dir.join("instatray-window.exe")]
    } else {
        vec![dir.join("instatray-window")]
    }
}

// ---------------------------------------------------------------- finding the tools

/// Homebrew's bin folder on Apple Silicon (its own prefix: installs from it refuse a Rosetta process).
pub const ARM_BREW_BIN: &str = "/opt/homebrew/bin";
/// macOS: asks whether this process runs translated by Rosetta (prints 1).
const ROSETTA_QUERY: [&str; 3] = ["/usr/sbin/sysctl", "-n", "sysctl.proc_translated"];

/// An `x86_64` build on an Apple Silicon Mac (the native build never is): Homebrew on /opt/homebrew refuses
/// installs from such a process.
pub fn running_under_rosetta() -> bool {
    cfg!(all(target_os = "macos", target_arch = "x86_64"))
        && crate::proc::run(&strings(&ROSETTA_QUERY), &[]).is_ok_and(|o| o.text.trim() == "1")
}

/// Homebrew's two homes, Apple Silicon first, then Intel (the same two as src/common.sh `find_brew`: keep in sync).
pub const BREW_BIN_DIRS: [&str; 2] = [ARM_BREW_BIN, "/usr/local/bin"];
const MAC_BIN_DIRS: [&str; 4] = [BREW_BIN_DIRS[0], BREW_BIN_DIRS[1], "/usr/bin", "/bin"];

/// Where to look for a tool, in order. A .app started from Finder has a minimal PATH, so macOS lists them
/// explicitly; Windows checks the venv, winget's links, scoop, then PATH.
fn bin_dirs_for(windows: bool, home: &Path, env: &HashMap<String, String>) -> Vec<PathBuf> {
    if !windows {
        return MAC_BIN_DIRS.iter().map(PathBuf::from).collect();
    }
    let mut dirs = vec![venv_for(true, home, env).unwrap().join("Scripts")];
    let local = local_app_data(home, env);
    dirs.push(winget_dir(&local).join("Links"));
    dirs.push(home.join("scoop").join("shims"));
    let path = env.get("PATH").or_else(|| env.get("Path")).cloned().unwrap_or_default();
    for d in path.split(';') {
        if !d.trim().is_empty() {
            dirs.push(PathBuf::from(d.trim().replace('"', "")));
        }
    }
    dirs
}

pub fn bin_dirs() -> Vec<PathBuf> {
    let env = env_map();
    let mut dirs = bin_dirs_for(WINDOWS, home(), &env);
    if WINDOWS {
        let local = local_app_data(home(), &env);
        dirs.extend(winget_package_dirs(&winget_dir(&local).join("Packages")));
    }
    dirs
}

/// The folders of winget's portable packages (ffmpeg, deno) that hold a program: winget adds each to the user's
/// PATH when it may not link them, which a program already running doesn't see.
fn winget_package_dirs(packages: &Path) -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    walk_exe_dirs(packages, 4, &mut dirs);
    dirs.sort();
    dirs.dedup();
    dirs
}

fn walk_exe_dirs(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        let Ok(ft) = e.file_type() else { continue };
        if ft.is_dir() && depth > 0 {
            walk_exe_dirs(&p, depth - 1, out);
        } else if ft.is_file() && p.to_string_lossy().to_lowercase().ends_with(".exe") {
            out.push(dir.to_path_buf());
        }
    }
}

/// File names a tool can have: "yt-dlp" on macOS; yt-dlp.exe / .cmd / .bat on Windows.
pub fn exe_names(windows: bool, tool: &str) -> Vec<String> {
    if windows {
        vec![format!("{tool}.exe"), format!("{tool}.cmd"), format!("{tool}.bat")]
    } else {
        vec![tool.to_string()]
    }
}

/// The PATH handed to yt-dlp (it finds ffmpeg and deno through it).
pub fn path_env(dirs: &[PathBuf], windows: bool) -> String {
    dirs.iter().map(|d| d.to_string_lossy().into_owned()).collect::<Vec<_>>().join(if windows { ";" } else { ":" })
}

/// The oldest Python that may create the venv (yt-dlp needs 3.10; keep in sync with windows/install.ps1).
const MIN_PYTHON_MINOR: u32 = 10;

/// Python installs that can create the venv (Windows), newest first: every `Python3NN` folder (3.10 or newer) of
/// the per-user and the all-users installs. The python.exe under WindowsApps is only a Microsoft Store shortcut,
/// so it is never used.
pub fn python_candidates(home: &Path, env: &HashMap<String, String>) -> Vec<PathBuf> {
    let local = local_app_data(home, env);
    let pf = env.get("ProgramFiles").cloned().unwrap_or_else(|| "C:\\Program Files".into());
    let mut found = Vec::new();
    for base in [local.join("Programs").join("Python"), PathBuf::from(pf)] {
        let names: Vec<String> = std::fs::read_dir(&base)
            .map(|entries| entries.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
            .unwrap_or_default();
        found.extend(python_folders(&names).into_iter().map(|n| base.join(n).join("python.exe")));
    }
    found
}

/// Of a folder's names, the Python installs new enough (`Python312`), newest first.
fn python_folders(names: &[String]) -> Vec<&str> {
    let mut found: Vec<(u32, &str)> = names
        .iter()
        .filter_map(|n| {
            let minor: u32 = n.strip_prefix("Python3")?.parse().ok()?;
            (minor >= MIN_PYTHON_MINOR).then_some((minor, n.as_str()))
        })
        .collect();
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    found.into_iter().map(|(_, n)| n).collect()
}

/// The venv's interpreter (Windows): the probes run with it.
pub fn venv_python(venv: &Path) -> PathBuf {
    venv.join("Scripts").join("python.exe")
}

// ---------------------------------------------------------------- opening things

/// Shows the file selected in Finder (macOS).
#[cfg_attr(
    all(windows, not(test)),
    expect(dead_code, reason = "Windows reveals through ShellExecute; the tests still check it")
)]
fn reveal_command(file: &str) -> Vec<String> {
    strings(&["open", "-R", file])
}

/// What Explorer is told to show a file selected: `/select,"C:\My Videos\a.mp4"` — the path alone in quotes,
/// backslashes only. It has to reach Explorer exactly so: as an argument of a started program Rust quotes all of
/// it and escapes the quotes inside, which Explorer doesn't understand (it opened Documents instead), so it goes
/// as `ShellExecute`'s parameters, which are passed on as they are (`reveal`).
#[cfg_attr(not(any(windows, test)), expect(dead_code, reason = "Windows only; the tests check it everywhere"))]
fn explorer_select(file: &str) -> String {
    format!("/select,\"{}\"", file.replace('/', "\\"))
}

/// Shows the file selected in Finder / Explorer.
#[cfg(not(windows))]
pub fn reveal(file: &str) {
    crate::proc::start(&reveal_command(file), &[]);
}

/// Shows the file selected in Finder / Explorer.
#[cfg(windows)]
pub fn reveal(file: &str) {
    shell_execute("explorer.exe", Some(&explorer_select(file)));
}

/// The system's own thumbnail of a file, as Finder shows it (macOS Quick Look: `<out_dir>/<file name>.png`, `size`
/// pixels on its longer side); None on Windows, where the window's thumbnails come from ffmpeg (thumbs.rs).
pub fn quick_look_command(windows: bool, file: &Path, out_dir: &Path, size: u32) -> Option<Vec<String>> {
    if windows {
        return None;
    }
    let mut cmd = strings(&["/usr/bin/qlmanage", "-t", "-s", &size.to_string(), "-o"]);
    cmd.push(out_dir.to_string_lossy().into_owned());
    cmd.push(file.to_string_lossy().into_owned());
    Some(cmd)
}

/// Text to put between the quotes of an AppleScript string (osascript -e): backslashes and quotes escaped.
fn apple_script_text(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Opens a file, a folder or a web address with its default app, macOS (Windows uses `ShellExecute`: see
/// `shell_open`).
#[cfg_attr(
    all(windows, not(test)),
    expect(dead_code, reason = "Windows opens through ShellExecute; the tests still check it")
)]
fn open_command(target: &str) -> Vec<String> {
    strings(&["open", target])
}

/// A file, a folder or a web address, opened with its default app.
#[cfg(not(windows))]
pub fn shell_open(target: &str) {
    crate::proc::start(&open_command(target), &[]);
}

/// Windows: a file or folder opens with its default app, anything else goes to the browser (`ShellExecute`:
/// "cmd /c start" would read & in a web address as a command separator).
#[cfg(windows)]
pub fn shell_open(target: &str) {
    shell_execute(target, None);
}

/// `ShellExecute`'s "open" of a file, folder, address or program; `parameters` reach a program as they are.
#[cfg(windows)]
fn shell_execute(target: &str, parameters: Option<&str>) {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let (verb, file) = (wide("open"), wide(target));
    let parameters = parameters.map(wide);
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            file.as_ptr(),
            parameters.as_ref().map_or(std::ptr::null(), Vec::as_ptr),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    if (r as isize) <= 32 {
        crate::log::write(format!("ERROR opening {target}: {}", r as isize));
    }
}

/// A NUL-terminated UTF-16 string for the Windows API.
#[cfg(windows)]
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// macOS: runs an AppleScript.
fn osascript(script: &str) -> Vec<String> {
    strings(&["osascript", "-e", script])
}

/// macOS: a system notification.
pub fn notification_command(title: &str, text: &str) -> Vec<String> {
    osascript(&format!(
        "display notification \"{}\" with title \"{}\"",
        apple_script_text(text),
        apple_script_text(title)
    ))
}

/// macOS: a Terminal window running a command after an `echo` of its title (the Pixiv login). The title goes
/// inside '…' in a shell line inside an AppleScript string: no quotes in it.
pub fn terminal_command(title: &str, command: &[&str]) -> Vec<String> {
    osascript(&format!(
        "tell application \"Terminal\"\n activate\n do script \"clear; echo '{title}'; {}\"\nend tell",
        command.join(" ")
    ))
}

/// macOS: opens a .command file in Terminal.
pub fn open_in_terminal(file: &str) -> Vec<String> {
    strings(&["open", "-a", "Terminal", file])
}

/// macOS: installs a .pkg with the administrator password asked in the system's own dialog.
pub fn install_pkg_as_admin(pkg: &str) -> Vec<String> {
    osascript(&format!(
        "do shell script \"/usr/sbin/installer -pkg \" & quoted form of \"{}\" & \" -target /\" with administrator privileges",
        apple_script_text(pkg)
    ))
}

/// What AppleScript answers when the user cancels its dialog (e.g. the password one).
pub const APPLE_SCRIPT_CANCELLED: &str = "-128";

/// macOS: curl, failing on HTTP errors, quiet, with these arguments.
pub fn curl(args: &[&str]) -> Vec<String> {
    let mut cmd = strings(&["/usr/bin/curl", "-fsSL", "--connect-timeout", "20"]);
    cmd.extend(args.iter().map(ToString::to_string));
    cmd
}

/// Windows: deletes one value of a registry key (the Run key's entries for "Abrir al iniciar sesión").
pub fn reg_delete_value(key: &str, value: &str) -> Vec<String> {
    strings(&["reg", "delete", key, "/v", value, "/f"])
}

/// macOS: where the login items of a user's own `LaunchAgents` live.
pub fn launch_agents_dir(home: &Path) -> PathBuf {
    home.join("Library").join("LaunchAgents")
}

/// How many names (hard links) a file has; 1 where the system doesn't say (Windows: no "Ver" links are made
/// there).
pub fn link_count(m: &std::fs::Metadata) -> u64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        m.nlink()
    }
    #[cfg(not(unix))]
    {
        let _ = m;
        1
    }
}

/// Windows: a PowerShell script, passed base64-encoded (UTF-16LE) so no quoting can break it.
pub fn powershell(script: &str) -> Vec<String> {
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    strings(&[
        "powershell.exe",
        "-NoProfile",
        "-NonInteractive",
        "-ExecutionPolicy",
        "Bypass",
        "-EncodedCommand",
        &crate::b64::encode(&bytes),
    ])
}

/// A visible console running a command and staying open (the Pixiv login), Windows.
pub fn console_command(title: &str, command: &[&str]) -> Vec<String> {
    let mut cmd = strings(&["cmd.exe", "/c", "start", title, "cmd.exe", "/k"]);
    cmd.extend(command.iter().map(ToString::to_string));
    cmd
}

// ---------------------------------------------------------------- Windows installs

pub fn winget_install(winget: &str, id: &str) -> Vec<String> {
    winget_cmd(winget, "install", id)
}

pub fn winget_upgrade(winget: &str, id: &str) -> Vec<String> {
    winget_cmd(winget, "upgrade", id)
}

/// The flags are install.ps1's `Winget-Install` (keep in sync with windows/install.ps1).
fn winget_cmd(winget: &str, verb: &str, id: &str) -> Vec<String> {
    strings(&[
        winget,
        verb,
        "--id",
        id,
        "-e",
        "--silent",
        "--disable-interactivity",
        "--accept-source-agreements",
        "--accept-package-agreements",
    ])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()
    }

    #[test]
    fn folders() {
        let home = Path::new("/Users/me");
        assert_eq!(
            state_dir_for(false, home, &env(&[])),
            home.join("Library").join("Application Support").join(APP_NAME)
        );
        assert_eq!(state_dir_for(true, home, &env(&[("APPDATA", "C:/R")])), PathBuf::from("C:/R").join(APP_NAME));
        assert!(venv_for(false, home, &env(&[])).is_none());
    }

    #[test]
    fn windows_downloads() {
        let out = "\r\nHKEY_CURRENT_USER\\...\r\n    {374DE290-123F-4565-9164-39C4925E467B}    REG_EXPAND_SZ    %USERPROFILE%\\Downloads\r\n";
        assert_eq!(
            parse_windows_downloads(out, &env(&[("USERPROFILE", "C:\\Users\\me")])),
            Some("C:\\Users\\me\\Downloads".into())
        );
        assert_eq!(parse_windows_downloads(out, &env(&[])), None);
        let moved = "    {374DE290-123F-4565-9164-39C4925E467B}    REG_SZ    Z:\\Descargas";
        assert_eq!(parse_windows_downloads(moved, &env(&[])), Some("Z:\\Descargas".into()));
        assert_eq!(parse_windows_downloads("nothing", &env(&[])), None);
    }

    #[test]
    fn commands() {
        assert_eq!(explorer_select("C:/My Videos/a.mp4"), "/select,\"C:\\My Videos\\a.mp4\"");
        assert_eq!(reveal_command("/a b.mp4"), strings(&["open", "-R", "/a b.mp4"]));
        assert_eq!(quick_look_command(true, Path::new("C:/a.mp4"), Path::new("C:/t"), 256), None);
        assert_eq!(
            quick_look_command(false, Path::new("/v/a b.mp4"), Path::new("/t"), 256),
            Some(strings(&["/usr/bin/qlmanage", "-t", "-s", "256", "-o", "/t", "/v/a b.mp4"]))
        );
        assert_eq!(open_command("https://a.example/?x=1&y=2"), strings(&["open", "https://a.example/?x=1&y=2"]));
        assert_eq!(exe_names(true, "deno"), strings(&["deno.exe", "deno.cmd", "deno.bat"]));
        assert_eq!(path_env(&[PathBuf::from("a"), PathBuf::from("b")], true), "a;b");
        assert_eq!(apple_script_text("a\"b\\"), "a\\\"b\\\\");
        assert_eq!(curl(&["-o", "f"])[4..], strings(&["-o", "f"]));
        assert!(install_pkg_as_admin("/t/H\"b.pkg")[2].contains("quoted form of \"/t/H\\\"b.pkg\""));
        let bar = helper_in(Path::new("C"), "InstaTrayBar");
        assert_eq!(
            bar,
            Path::new("C").join("Helpers").join("InstaTrayBar.app").join("Contents").join("MacOS").join("InstaTrayBar")
        );
        assert!(notification_command("T", "x")
            .last()
            .unwrap()
            .starts_with("display notification \"x\" with title \"T\""));
        assert!(terminal_command("Hola", &["/b/gdl", "oauth:pixiv"])[2]
            .contains("do script \"clear; echo 'Hola'; /b/gdl oauth:pixiv\""));
        assert_eq!(open_in_terminal("/a.command"), strings(&["open", "-a", "Terminal", "/a.command"]));
        assert_eq!(launch_agents_dir(Path::new("/h")), Path::new("/h").join("Library").join("LaunchAgents"));
        assert_eq!(reg_delete_value("HKCU\\R", "IT"), strings(&["reg", "delete", "HKCU\\R", "/v", "IT", "/f"]));
    }

    #[test]
    fn home_folders_and_the_front() {
        let home = Path::new("/Users/me");
        assert_eq!(play_dir_in(home), home.join("Movies").join(".InstaTray-play"));
        assert!(needs_play_link(false, home, &home.join("Documents").join("Videos").join("a.mp4")));
        assert!(needs_play_link(false, home, &home.join("Downloads").join("a.mp4")));
        assert!(!needs_play_link(false, home, &home.join("Movies").join("a.mp4")));
        assert!(!needs_play_link(true, home, &home.join("Documents").join("a.mp4")));
        assert!(GUARDED_HOME_FOLDERS.iter().all(|f| SHARED_HOME_FOLDERS.contains(f)));
        let dir = Path::new("/b");
        assert_eq!(window_exes(dir, false), [dir.join("instatray-window")]);
        assert_eq!(window_exes(dir, true), [dir.join(WINDOW_EXE), dir.join("instatray-window.exe")]);
    }

    /// Ported from `PlatformTest` (the Java back's tool lookup and installs).
    #[test]
    fn windows_tools() {
        // winget without symbolic links: the tools are only in their package folders
        let packages = crate::testkit::temp_dir("winget");
        let ffmpeg_bin = packages.join("Gyan.FFmpeg_x").join("ffmpeg-9-full_build").join("bin");
        let deno_dir = packages.join("DenoLand.Deno_x");
        std::fs::create_dir_all(&ffmpeg_bin).unwrap();
        std::fs::create_dir_all(&deno_dir).unwrap();
        for f in [ffmpeg_bin.join("ffmpeg.exe"), ffmpeg_bin.join("ffprobe.exe"), deno_dir.join("deno.exe")] {
            std::fs::write(f, b"").unwrap();
        }
        std::fs::write(packages.join("Gyan.FFmpeg_x").join("ffmpeg-9-full_build").join("README.txt"), b"").unwrap();
        assert_eq!(winget_package_dirs(&packages), vec![deno_dir, ffmpeg_bin]);
        assert_eq!(winget_package_dirs(&packages.join("nope")), [] as [PathBuf; 0]);
        let _ = std::fs::remove_dir_all(&packages);

        assert_eq!(exe_names(false, "ffmpeg"), strings(&["ffmpeg"]));
        assert_eq!(path_env(&[PathBuf::from("a"), PathBuf::from("b")], false), "a:b");
        // every Python 3.10 or newer, newest first; never the Store shortcut
        let names = strings(&["Python39", "Python313", "Python310", "Python3x", "Launcher", "Python314"]);
        assert_eq!(python_folders(&names), ["Python314", "Python313", "Python310"]);
        let local = crate::testkit::temp_dir("pythons");
        std::fs::create_dir_all(local.join("Programs").join("Python").join("Python312")).unwrap();
        std::fs::create_dir_all(local.join("Microsoft").join("WindowsApps")).unwrap();
        let e = env(&[("LOCALAPPDATA", &local.to_string_lossy()), ("ProgramFiles", "/no/such/folder")]);
        let pythons = python_candidates(Path::new("/C/Users/ana"), &e);
        assert_eq!(pythons, [local.join("Programs").join("Python").join("Python312").join("python.exe")]);
        let _ = std::fs::remove_dir_all(&local);
        let w = winget_install("winget", "Gyan.FFmpeg");
        for flag in ["--silent", "--accept-package-agreements", "--accept-source-agreements", "-e"] {
            assert!(w.contains(&flag.to_string()), "{flag}");
        }
        assert_eq!(
            console_command("t", &["gdl.exe", "oauth:pixiv"]),
            strings(&["cmd.exe", "/c", "start", "t", "cmd.exe", "/k", "gdl.exe", "oauth:pixiv"])
        );
    }

    #[test]
    fn bin_dirs_windows() {
        let d = bin_dirs_for(
            true,
            Path::new("C:/Users/me"),
            &env(&[("LOCALAPPDATA", "C:/L"), ("Path", "C:\\x;;\"C:\\y\"")]),
        );
        assert_eq!(d[0], PathBuf::from("C:/L").join(APP_NAME).join("tools").join("Scripts"));
        assert!(d.contains(&PathBuf::from("C:\\y")));
        assert_eq!(bin_dirs_for(false, Path::new("/"), &env(&[]))[0], PathBuf::from("/opt/homebrew/bin"));
    }
}
