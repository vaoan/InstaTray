//! What differs between macOS and Windows: folders, where the download tools live, how to open things.
//! Everything takes the OS as an argument so both sides are testable on either system; the no-argument
//! shortcuts use the running OS. (Port of Platform.java.)
//!
//! macOS: tools from Homebrew. Windows: Python, ffmpeg and deno from winget; yt-dlp and gallery-dl in the
//! app's own Python venv (the catch-all probes import their Python packages).

use std::collections::HashMap;
use std::env;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

pub const WINDOWS: bool = cfg!(windows);

pub fn home() -> &'static Path {
    static HOME: OnceLock<PathBuf> = OnceLock::new();
    HOME.get_or_init(|| {
        let var = if WINDOWS { "USERPROFILE" } else { "HOME" };
        env::var_os(var).map_or_else(|| PathBuf::from("."), PathBuf::from)
    })
}

pub fn env_map() -> HashMap<String, String> {
    env::vars().collect()
}

/// A file of the macOS bundle: Contents/Resources/<name>, next to Contents/MacOS/<this program>.
pub fn bundle_resource(name: &str) -> Option<PathBuf> {
    Some(env::current_exe().ok()?.parent()?.join("../Resources").join(name))
}

// ---------------------------------------------------------------- folders

/// Settings, history, log: ~/Library/Application Support/InstaTray or %APPDATA%\InstaTray.
pub fn state_dir_for(windows: bool, home: &Path, env: &HashMap<String, String>) -> PathBuf {
    if !windows {
        return home.join("Library/Application Support/InstaTray");
    }
    env.get("APPDATA").map_or_else(|| home.join("AppData").join("Roaming"), PathBuf::from).join("InstaTray")
}

pub fn state_dir() -> PathBuf {
    state_dir_for(WINDOWS, home(), &env_map())
}

/// Windows only: %LOCALAPPDATA%\InstaTray (the tools venv lives in "tools").
pub fn local_dir(windows: bool, home: &Path, env: &HashMap<String, String>) -> Option<PathBuf> {
    if !windows {
        return None;
    }
    Some(env.get("LOCALAPPDATA").map_or_else(|| home.join("AppData").join("Local"), PathBuf::from).join("InstaTray"))
}

/// The venv holding yt-dlp and gallery-dl on Windows; None on macOS.
pub fn venv_for(windows: bool, home: &Path, env: &HashMap<String, String>) -> Option<PathBuf> {
    local_dir(windows, home, env).map(|l| l.join("tools"))
}

pub fn venv() -> Option<PathBuf> {
    venv_for(WINDOWS, home(), &env_map())
}

/// macOS: ~/Documents/Videos. Windows: the user's Videos folder, in its own InstaTray subfolder.
pub fn default_videos_dir_for(windows: bool, home: &Path) -> PathBuf {
    if windows {
        home.join("Videos").join("InstaTray")
    } else {
        home.join("Documents").join("Videos")
    }
}

pub fn default_videos_dir() -> PathBuf {
    default_videos_dir_for(WINDOWS, home())
}

/// The registry value that holds the Downloads folder (Windows lets the user move it to another drive).
pub fn downloads_query() -> Vec<String> {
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
pub fn parse_windows_downloads(reg_output: &str, env: &HashMap<String, String>) -> Option<String> {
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

// ---------------------------------------------------------------- finding the tools

const MAC_BIN_DIRS: [&str; 4] = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin", "/bin"];

/// Where to look for a tool, in order. A .app started from Finder has a minimal PATH, so macOS lists them
/// explicitly; Windows checks the venv, winget's links, scoop, then PATH.
pub fn bin_dirs_for(windows: bool, home: &Path, env: &HashMap<String, String>) -> Vec<PathBuf> {
    if !windows {
        return MAC_BIN_DIRS.iter().map(PathBuf::from).collect();
    }
    let mut dirs = vec![venv_for(true, home, env).unwrap().join("Scripts")];
    let local = local_dir(true, home, env).unwrap();
    let local = local.parent().unwrap_or(&local).to_path_buf(); // %LOCALAPPDATA%
    dirs.push(local.join("Microsoft").join("WinGet").join("Links"));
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
        let local = local_dir(true, home(), &env).unwrap();
        let local = local.parent().unwrap_or(&local).to_path_buf();
        dirs.extend(winget_package_dirs(&local.join("Microsoft").join("WinGet").join("Packages")));
    }
    dirs
}

/// The folders of winget's portable packages (ffmpeg, deno) that hold a program: winget adds each to the user's
/// PATH when it may not link them, which a program already running doesn't see.
pub fn winget_package_dirs(packages: &Path) -> Vec<PathBuf> {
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

/// Python installs that can create the venv (Windows), newest first. The python.exe under WindowsApps is only a
/// Microsoft Store shortcut, so it is never used.
pub fn python_candidates(home: &Path, env: &HashMap<String, String>) -> Vec<PathBuf> {
    let local = local_dir(true, home, env).unwrap();
    let local = local.parent().unwrap_or(&local).to_path_buf();
    let pf = env.get("ProgramFiles").cloned().unwrap_or_else(|| "C:\\Program Files".into());
    let mut found = Vec::new();
    for base in [local.join("Programs").join("Python"), PathBuf::from(pf)] {
        for minor in (9..=14).rev() {
            found.push(base.join(format!("Python3{minor}")).join("python.exe"));
        }
    }
    found
}

/// The venv's interpreter (Windows): the probes run with it.
pub fn venv_python(venv: &Path) -> PathBuf {
    venv.join("Scripts").join("python.exe")
}

// ---------------------------------------------------------------- appearance

/// `reg query …\Personalize /v AppsUseLightTheme` prints "`AppsUseLightTheme`    `REG_DWORD`    0x0" in dark mode.
pub fn parse_windows_dark(reg_output: &str) -> bool {
    for line in reg_output.lines() {
        let t = line.trim();
        if !t.starts_with("AppsUseLightTheme") {
            continue;
        }
        let parts: Vec<&str> = t.split_whitespace().collect();
        return parts.len() >= 3 && parts[parts.len() - 1].eq_ignore_ascii_case("0x0");
    }
    false
}

// ---------------------------------------------------------------- opening things

/// Shows the file selected in Finder / Explorer. Explorer wants only the path in quotes after "/select,".
pub fn reveal_command(windows: bool, file: &str) -> Vec<String> {
    if windows {
        vec!["explorer.exe".into(), "/select,".into(), format!("\"{}\"", file.replace('/', "\\"))]
    } else {
        strings(&["open", "-R", file])
    }
}

/// Text to put between the quotes of an AppleScript string (osascript -e): backslashes and quotes escaped.
pub fn apple_script_text(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}

/// Opens a file, a folder or a web address with its default app.
pub fn open_command(windows: bool, target: &str) -> Vec<String> {
    if windows {
        // "start" needs an empty title first, or a quoted target is taken as the title
        vec!["cmd.exe".into(), "/c".into(), "start".into(), "\"\"".into(), target.to_string()]
    } else {
        strings(&["open", target])
    }
}

/// A visible console running a command and staying open (the Pixiv login), Windows.
pub fn console_command(title: &str, command: &[&str]) -> Vec<String> {
    let mut cmd = strings(&["cmd.exe", "/c", "start", title, "cmd.exe", "/k"]);
    cmd.extend(command.iter().map(ToString::to_string));
    cmd
}

// ---------------------------------------------------------------- Windows installs

/// winget package of each tool that winget installs (yt-dlp and gallery-dl go in the venv with pip).
pub fn winget_id(tool: &str) -> Option<&'static str> {
    match tool {
        "ffmpeg" => Some("Gyan.FFmpeg"),
        "deno" => Some("DenoLand.Deno"),
        "python" => Some("Python.Python.3.12"),
        _ => None,
    }
}

/// Tools that live in the venv on Windows.
pub fn in_venv(tool: &str) -> bool {
    tool == "yt-dlp" || tool == "gallery-dl"
}

pub fn winget_install(winget: &str, id: &str) -> Vec<String> {
    winget_cmd(winget, "install", id)
}

pub fn winget_upgrade(winget: &str, id: &str) -> Vec<String> {
    winget_cmd(winget, "upgrade", id)
}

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

/// yt-dlp is installed as "yt-dlp[default]": the extra brings yt-dlp-ejs, the scripts that solve YouTube's JS
/// challenges with deno. Without it YouTube offers only storyboards.
pub fn pip_install(venv: &Path, upgrade: bool, packages: &[&str]) -> Vec<String> {
    let mut cmd = vec![
        venv_python(venv).to_string_lossy().into_owned(),
        "-m".into(),
        "pip".into(),
        "install".into(),
        "--disable-pip-version-check".into(),
        "--quiet".into(),
    ];
    if upgrade {
        cmd.push("--upgrade".into());
    }
    for p in packages {
        cmd.push(if *p == "yt-dlp" { "yt-dlp[default]".into() } else { p.to_string() });
    }
    cmd
}

pub fn strings(parts: &[&str]) -> Vec<String> {
    parts.iter().map(ToString::to_string).collect()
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
            PathBuf::from("/Users/me/Library/Application Support/InstaTray")
        );
        assert_eq!(state_dir_for(true, home, &env(&[("APPDATA", "C:/R")])), PathBuf::from("C:/R").join("InstaTray"));
        assert_eq!(default_videos_dir_for(false, home), PathBuf::from("/Users/me/Documents/Videos"));
        assert_eq!(default_videos_dir_for(true, home), home.join("Videos").join("InstaTray"));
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
    fn dark_and_commands() {
        assert!(parse_windows_dark("    AppsUseLightTheme    REG_DWORD    0x0"));
        assert!(!parse_windows_dark("    AppsUseLightTheme    REG_DWORD    0x1"));
        assert_eq!(reveal_command(true, "C:/My Videos/a.mp4")[2], "\"C:\\My Videos\\a.mp4\"");
        assert_eq!(reveal_command(false, "/a b.mp4"), strings(&["open", "-R", "/a b.mp4"]));
        assert_eq!(exe_names(true, "deno"), strings(&["deno.exe", "deno.cmd", "deno.bat"]));
        assert_eq!(path_env(&[PathBuf::from("a"), PathBuf::from("b")], true), "a;b");
        let pip = pip_install(Path::new("v"), true, &["yt-dlp", "gallery-dl"]);
        assert!(pip.contains(&"yt-dlp[default]".to_string()) && pip.contains(&"--upgrade".to_string()));
        assert_eq!(apple_script_text("a\"b\\"), "a\\\"b\\\\");
    }

    /// Ported from `PlatformTest` (the Java back's tool lookup and installs).
    #[test]
    fn windows_tools() {
        // winget without symbolic links: the tools are only in their package folders
        let packages = env::temp_dir().join(format!("instatray-winget-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&packages);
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
        let home = Path::new("/C/Users/ana");
        let e = env(&[("LOCALAPPDATA", "/C/Users/ana/AppData/Local"), ("ProgramFiles", "/C/Program Files")]);
        let pythons = python_candidates(home, &e);
        assert!(pythons.iter().all(|p| !p.to_string_lossy().contains("WindowsApps")));
        assert!(pythons[0].to_string_lossy().contains("Python"), "{pythons:?}");
        let w = winget_install("winget", "Gyan.FFmpeg");
        for flag in ["--silent", "--accept-package-agreements", "--accept-source-agreements", "-e"] {
            assert!(w.contains(&flag.to_string()), "{flag}");
        }
        assert!(in_venv("yt-dlp") && in_venv("gallery-dl") && winget_id("yt-dlp").is_none());
        assert!(winget_id("ffmpeg").is_some() && winget_id("deno").is_some());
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
        assert_eq!(d[0], PathBuf::from("C:/L").join("InstaTray").join("tools").join("Scripts"));
        assert!(d.contains(&PathBuf::from("C:\\y")));
        assert_eq!(bin_dirs_for(false, Path::new("/"), &env(&[]))[0], PathBuf::from("/opt/homebrew/bin"));
    }
}
