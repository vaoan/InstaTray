# InstaTray — notes for Claude

macOS menu-bar app (back in Rust, window in Java/Swing; see "Back and front"), also Windows (notification area; see "Windows" below), that watches the clipboard for video links of 30 sites (`Site` +
`Links.RULES` in the engine library `core/`) and downloads them through its own ordered queue with one of two engines
(`Site.engine()`): yt-dlp for video sites, gallery-dl for artists' own platforms (Pixiv, FANBOX, Fantia, DeviantArt,
Misskey, Mastodon). Two catch-all sites (`OTHER` = yt-dlp, `OTHER_GALLERY` = gallery-dl limited to
`Probe.CREATOR_PLATFORMS`) take any other URL the libraries accept; see "Catch-all sites" below. Each site uses the newest `*cookie*.txt` in
`~/Downloads` whose name mentions it (`Cookies.find`). Output: one folder, default `~/Documents/Videos`, user-changeable,
optional per-site subfolders. History keys are `ig:`, `yt:`, `x:`, `twclip:`, `twvod:` + id.
User-facing docs (Spanish) are in README.md — keep it in sync with every feature change.

## Back and front (two processes; user asked, 2026-12-26)
The user wants the interface fully closable with everything still working, and asked for the most memory-efficient
language for the part that always runs: **the back is Rust** (`back/`, 2026-12-26, switched in one go — user chose
"De una vez"; the Java back was deleted). The window stays Java. Keep the channel language-neutral and documented.
- **Back** = `instatray-back` (`back/app`, bin name differs from the `InstaTray` launcher: APFS is case-insensitive):
  menu-bar item + menu (user: the icon stays with the back), clipboard, queue, downloads, choices, history,
  notifications. Never builds a window. `frontlink.rs` owns the front: starts `java -cp InstaTray.jar InstaTray
  --front [--show]` with the JVM options (own class-data archive `instatray-front.jsa`; java from `INSTATRAY_JAVA`,
  set by launcher.sh, or `java.txt` next to the exe on Windows; jar from `INSTATRAY_JAR`, next to the exe, or
  `../Resources/InstaTray.jar`), takes its connection (`channel::Handoff`), sends `show`/`quit`. `backlink.rs`
  answers one connection from `Back` = the four hosts + `Prefs` (submits run in order on one thread per connection).
- **Front** = `InstaTray --front [--show]` → `Front` (Java): DownloadsWindow, SettingsDialog, ActionsDialog over
  `RemoteHost` (implements the four hosts; `prefs()` is a `Prefs` whose `Store` sends `set` and whose values come
  from each `state`'s `prefs`, `Prefs.refresh`). Holds no state; exits when the connection closes. `InstaTray.main`
  is only the front's entry now.
- Channel = **`PROTOCOL.md`** (the contract: JSON lines on loopback 48623; Rust writes the shapes in
  `back/app/src/wire.rs`, Java reads them in `src/Wire.java` with `src/Json.java`). Any change to what crosses it goes
  into PROTOCOL.md + wire.rs + Wire.java + RemoteTest. `test/RemoteTest.java` runs the Java front against
  `back/app/examples/fake_back.rs` (real channel code, fake hosts, text commands to inspect it; SKIP if not built —
  test.sh builds it). A connection whose first line is `{` + hello is the front; anything else is the old one-line
  text command (each on its own thread: a command stuck on a TCC prompt must not stop the channel).
  `set` keys = settings.properties keys (`prefs.rs` `apply`/`snapshot`) + `paused`.
- Hidden front at start when `frontAtStart` (Ajustes → Inicio → "Cargar también la ventana", default OFF since
  2026-12-26: user chose memory over an instant window); "Mostrar ventana"/second launch/Windows double-click →
  `show` event or a new front with `--show`. Menu: "Cerrar interfaz" (`quit` event; also control `closefront`) and
  "Salir del todo". Front stderr → `front.log`. Closing the window (red button, ⌘W) ends the front too (user asked,
  2026-12-26: "cierra la interfaz, esa es la idea"), except with `frontAtStart` on, where it only hides
  (`Front.closeWindow`; previews keep hiding).
- macOS won't let the front (started in the background) take focus: `Front.raise()` = always-on-top for 400 ms,
  then show again (the very first ordering-in right after launch can be lost).
- Pickers (folder, cookie file) run in the front (`RemoteHost.chooseVideosDir/chooseCookieFile`) and set the pref.
- Windows: same design (`InstaTray.exe` = the back, GUI subsystem; javaw for the front); untested on a real Windows.

## Engine in two languages (user: "Mantener ambos iguales", 2026-12-26)
The engine exists twice and must stay identical: Java `core/` (published for Unichat, below) and Rust `back/engine`
(crate `instatray-engine`, what the app uses). **Every engine change goes into both**, with tests on both sides.
- Same names in snake_case (`links::find`, `cookies::for_link`, `fetch::run`, `probe`, `progress`…), same constants
  and reason strings. Cancel = `Cancel` token (mutex + condvar; `fetch::run` clears it on CANCELLED) instead of
  Java's interrupt; `Listener` is `&mut dyn`; tool trees are killed as a group (Unix) / `taskkill /T` (Windows).
- Java regex features the `regex` crate lacks (look-around) are hand-written; `jre.rs` translates the rest to Java's
  ASCII `\s \d \w \b`. `java.net.URI` resolution is ported.
- Parity: `back/engine/tests/java_parity.tsv` (1,056 cases: links, candidates, hosts, keys, page scans, URL
  resolution, qualities, progress, cookie names, leftovers, dates) is generated from the Java library by
  `JavaParity.java` next to it and checked by `java_parity.rs`. Regenerate it after a Java engine change.
- Known Java bugs kept in Java (Rust differs on purpose): `Links.shortKey` throws on `ytdl:x`/`embed:x`/`gdl:x`;
  `Processes.killAndWait` doesn't force-kill children that ignore TERM after the parent exits; Probe's timeout kills
  only python, not its children.

## Engine library (`core/`, package `instatray.core`)
The download engine is a separate library that depends on nothing but the JDK (no AWT/Swing/`Lang`/`AeroIcon`: those
stay in the app). Unichat (another app of the user's) uses it through JitPack, so its public API is a contract: add,
don't rename. Texts are English/tool words; the app translates (`SiteNames.display/label/folderName`, the `Fetch.*`
reason constants mapped in `DownloadQueue.reasonText`).
- `Site` (+ `Engine`): engine, label (catch-alls: "Other sites"/"Embedded video"; the app's Spanish names and
  subfolders come from `SiteNames.folderName`), yt-dlp template, cookie keys/domains, `Site.named()`.
- `Link` (`site, key, url`; `libraryName()` = extractor/category of catch-alls). `Links` — `RULES`, `find`,
  `otherCandidates`, `pageVideos`/`PageVideos`, `bestQualities`, `resolveUrl`, `host`, `baseDomain`, `shortKey`.
- `Cookies` — `find(dir, site)`, `forDomain(dir, domain)`, `forLink`, `domainsFor`, `writeSite`, `writeDomain`,
  `lineIn`. The folder is a parameter (InstaTray passes `~/Downloads`).
- `Probe` — the catch-all probes (`links(urls, withEmbeds)`, cached); the app gives it the Python per tool
  (`ToolSetup.libraryPython`: Homebrew shebang via `Probe.shebangPython`, or the Windows venv), its env and its log.
- `Tools` — paths of yt-dlp / gallery-dl / ffmpeg (null = missing) + `environment()` (the app's: `ToolSetup.toolEnvironment()`).
  The library never installs anything.
- `Fetch` — `run(Request(link, outDir, nameTag, cookies, limit), tools, listener)` → `Result(outcome, reason, files,
  title)`; `command(...)` builds the command line (public for tests); `Listener` gets progress/title/raw lines (+
  `destination`, `log` defaults). Blocking; output read on its own thread. **Cancel = interrupt the calling thread**:
  kills the tool and its children (`killAndWait`), deletes announced partials, returns CANCELLED with the interrupt
  consumed. `nameTag` adds " [tag]" before the extension (InstaTray passes null: names unchanged). The tool gets a
  temporary filtered cookie copy, deleted afterwards. `Failure` classifies failures (permanent vs retry).
  `toPlayableMp4` (gallery-dl results; the app calls it).
  Since core-1.0.5: `PUBLISHED_PREFIX` line (`--print before_dl:PUBLISHED %(upload_date)s`) → `Listener.published`
  (default no-op); `publishedDate(Request, Tools)` (+ `publishedDateCommand`: `--skip-download --print
  %(upload_date)s`, cookies, 45 s) and `uploadDate(text)` (validates YYYYMMDD).
- Behind `Fetch` (package-private, free to change; `Fetch`'s public methods only forward to them): `Commands` (the
  command lines), `FetchOutput` (reads the running tool: one small method per kind of line), `CookieCopy`
  (try-with-resources temp copy), `Leftovers` (partials, `isLeftover`, `lowOnSpace`), `Media` (`plannedHeight`,
  `videoHeight`, `toPlayableMp4`), `Processes.killAndWait`. Behind `Links.pageVideos`: `PageScan`.
- `Quality` — resolution cap (BEST, P2160…P360): `ytDlpFormat()` = `bv*[height<=N]+ba/b[height<=N]/bv*+ba/b` (within
  the cap, else anything; the `-S` H.264-first sort is unchanged). `Request` has a 6th component `quality` (null =
  BEST); the 5-argument constructor stays (Unichat). gallery-dl ignores it (original files).
  7th component `fragments` (added after core-1.0.3): `--concurrent-fragments N` when > 1, yt-dlp only; the 5/6-arg constructors keep 1.
 With concurrent fragments each piece is `dest.part-FragN` (`.part` while downloading): `Output.fragments` reads
  "Total fragments: N" and a cancel deletes them by exact name (they were reused by a retry at another quality →
  mixed resolutions). A retryable failure with usable space < max(512 MB, biggest file the run touched — announced
  or "already downloaded"/"[Fixup…] of") becomes `DISK_FULL` (`Fetch.lowOnSpace`; ffmpeg's "Conversion failed!"
  doesn't always say why). `Progress` never goes backwards within a file (fragments report out of order).
  The app's Ajustes → Descargas → "Descarga rápida" (setting `fast`, default on, user asked) passes
  `Fetch.FAST_FRAGMENTS` = 8 (measured on a Twitch VOD: 649 → 1031 MB in 25 s).
- `Progress` — yt-dlp `PROG` lines (90/10 video+audio weighting), gallery-dl percent lines, `percent()`, speed/eta format.
- Published: root `pom.xml` builds ONLY `core/src` as `com.github.vaoan:InstaTray` (no deps, release 21),
  `jitpack.yml` (openjdk21). A release = annotated tag `core-X.Y.Z` pushed to GitHub; JitPack builds it on first
  request (`https://jitpack.io/com/github/vaoan/InstaTray/<tag>/build.log`). Check locally with
  `../unichat/mvnw -q -f pom.xml package`. License: `LICENSE` (0BSD).
- `core/test/instatray/core/*Test.java` — plain-main tests (`Check`), temp dirs and fake tool shell scripts only.

## Files
- The back is small modules wired in `back/app/src/main.rs` (user asked for clean/DRY/SOLID/KISS, 2026-12-21).
  Keep it so: a new feature goes in the module that owns it, or a new one; nothing but wiring and the control
  channel's commands goes into `main.rs`. Modules (the Java classes they replaced, for older notes below):
  - `prefs.rs` (`Prefs`, also kept in Java for the front's mirror) + `settings.rs` (settings.properties).
  - `tray/` (`TrayUi`, `Ui`, `NativeBar`): `mod.rs` = icon, menu, status line, badge, tooltip, notifications, the
    `Backend` trait; `mac.rs` = the Swift helper; `windows.rs` = `Shell_NotifyIconW`, menu, balloons, clipboard.
    Icons come from the `back/icon` crate (port of `AeroIcon`'s tray renders).
  - `queue.rs` (`DownloadQueue`): jobs.tsv, `Pending` + condvar worker, history, retries, `reason_text`, published
    dates; `fetching` holds the running `Cancel`. Tests without the worker.
  - `intake.rs` (`LinkIntake`): clipboard watcher (waits for `skip_what_is_copied` at start), `handle(text, force)`,
    pasted pages, the catch-all `Probe`, the notice.
  - `toolsetup.rs` (`ToolSetup`): `locate`, `ensure_tools`, `install_tools`, `upgrade_steps`, Homebrew install,
    `connect_pixiv`, `library_python`, `tool_environment`; reaches the app through `Ui` and `Gate`.
  - `setup.rs` (`Setup`), `jobfiles.rs` (`JobFiles`), `audio.rs` (`AudioExtract`), `residues.rs` (`Residues`),
    `cookiefiles.rs`, `autostart.rs`, `opener.rs` (`Opener`, `playable_path`), `proc.rs`, `platform.rs`, `log.rs`
    (`log::to(None)` in tests), `names.rs` (`SiteNames`/`Format`), `query.rs` (`JobQuery`), `job.rs`, `hosts.rs`
    (the four host traits), `wire.rs`, `channel.rs`, `backlink.rs`, `frontlink.rs`, `lang.rs`.
- The Java side (`src/`) is the front: windows, widgets, `RemoteHost`, `Prefs` mirror, `Job`/`JobView`/`JobQuery`
  for rendering and previews, `AeroIcon` (window/app icons), `Autostart`/`AudioExtract` (only their result types).
  - Host interfaces are split by who asks: `QueueHost` + `IntakeHost` (DownloadsWindow), `ActionsHost` + `QueueHost`
    (ActionsDialog), `SetupHost` + `Prefs` (SettingsDialog). `PreviewHost` implements all four for `--preview`.
    The windows never open files themselves: `QueueHost.open/reveal/openFolder/output` (defaults = local, the
    front's `RemoteHost` sends them to the back).
  - Widgets, one file each: `PillButton` (+ `paintButton`, `ellipsize`), `Switch`, `Choice`, `Chip`, `Glyph`,
    `GlassPanel`, `GlassScrollBar`, `PlaceholderField`, `NoticeBanner`, `JobRows` (the list, its renderer and mouse;
    `JobRows.Clicks`), `Form` (cards/option rows of both dialogs), `Menus`, `Dialogs` (confirm), `Fonts`, `Previews`,
    `Keys` (window shortcuts; `closeWith` = Esc + ⌘W).
- `src/Job.java` — one download: `id` (session-unique, how the channel names rows), status
  (QUEUED/DOWNLOADING/DONE/FAILED/CANCELLED), percent, retry attempt, `notBefore`, title, `published`, `author`, yt-dlp
  output (session only), announced destinations; persisted as TSV (11 columns: 9th title, 10th published
  `YYYYMMDD`/""/"-", 11th author/""/"-"; older 7–10-column lines still load). `bytes` (file size) is computed at load/after download, not saved.
- Publication date and author (user asked): `Fetch` prints them before downloading (`PUBLISHED`, `AUTHOR` =
  `Fetch.AUTHOR_FIELDS` `%(uploader,channel,creator,uploader_id)s`) → `Listener.published/author`; older DONE rows
  missing either get both from `queue.rs` `start_details` (`Fetch.details`: one line "date TAB author"), one at a
  time, only while idle, 3 s apart; no answer = retried next start (could be the network), what the site answered
  without = "-", gallery-dl sites = "-" (no cheap way to ask). Shown in the row ("publicado 20/12/2026 por X"),
  used by the published sorts and the author menu/search.
- Search and order (user asked: "un filtro complejo que en el front se debe poder ver sencillo"): `JobQuery` (words
  → sites (OR) / @author / hoy·ayer·semana·mes·año / borrados / -word / "phrase"; `Sort` NEWEST…SIZE, unfinished
  rows stay on top; setting `sort`) runs in the back (`query.rs`; `JobQuery.java` = same rules for previews, tests
  on both sides with the same cases). Site and author menus next to the sort (user asked: "filtros por source, por
  autor"; session only): `JobQuery.Menus`, options + counts come back as `filtered.sites/authors` (each counted with
  the other menu, ≤ 50 authors). Window minimum width 660 for the box + three menus. the window's search box + sort `Choice` under the chips call
  `QueueHost.filter`, which `RemoteHost` sends as `filter` in `state` and gets back as `filtered`. Bulk footer
  actions only touch the shown rows.
- `src/DownloadsWindow.java` — the only window: link field, filter chips, one painted row per job (buttons in a fixed
  column from `JobView.buttonBounds`), contextual footer, collapsible "Detalles" (yt-dlp output); polls every 500 ms;
  selection follows `Job` objects. Talks to the app only through `QueueHost`, `IntakeHost` and `Prefs`.
- `src/SettingsDialog.java` — "Ajustes" (⌘,), tabs General / Calidad / Cookies; each page scrolls
  (`scrolling()`, `GlassScrollBar`) and `fit()` = pack capped at the screen height (user asked for scroll when
  needed). Calidad (user asked): general cap (setting `quality`) + one menu per yt-dlp site (`quality.<SITE>`, absent =
  "Predeterminada (…)"). System Settings layout: a rounded `Card` per section (Apariencia, Carpeta, …), one `option()`
  row each (title + grey help left, control right: `Switch`, `Choice` pill menu, `PillButton`;
  menus and "Cambiar…" share `CONTROL_W`). Folder, clipboard, embeds, retries, notifications, cookie status,
  "Instalar o actualizar" (`installTools`: brew install missing + brew upgrade the four tools; no lock —
  runInstall waits for the running download, which may call ensureTools). No Homebrew → the button installs it too
  (user request): latest release's `Homebrew.pkg` (`homebrewPkgUrl`, github.com only) via `osascript … installer -pkg
  … with administrator privileges` (native password dialog); setup.command in Terminal only if that fails.
- `src/ActionsDialog.java` — "Acciones" of one row (⋯ column = `JobView.Action.ACTIONS`, `buttonBounds()[3]`, left of
  ✕/🗑; also the context menu), user asked for it: watch/reveal, file still at its path, quality of the file
  (`Fetch.videoHeight`: ffprobe next to ffmpeg) vs Ajustes vs today (`Fetch.plannedHeight`: same -f/-S with `--print
  %(height)s`, no download) → "Borrar y volver a bajar" only when `Inspection.canRedownload()` (file exists AND
  differs; rule tested in JobViewTest), confirm, `QueueHost.redownload` deletes `job.files` and enqueues. Reuses
  SettingsDialog's package-private card/option/help helpers. `ActionsDialog --preview DIR`.
  "Borrar archivo" (also context menu, `JobView.canDeleteFile`; user asked): `QueueHost.deleteFiles` deletes for
  good (no Trash), keeps the row (→ `missing`), and removes the `.InstaTray-play` hard link (else no space is freed);
  redownload does the same. Confirm with No by default (`Dialogs.confirmDeleteFile`).
- `src/AudioExtract.java` — Acciones → Sonido → "Extraer" (user asked: "the sound with the same quality it was
  downloaded with, using different encoders but always the one that compresses best"). Read as: never lose
  quality, smallest file that keeps it. Lossy sound (AAC/Opus/MP3: nearly always) = stream copy into its own
  format (`.m4a`, `.opus`, `.mp3`, else `.mka`); lossless sound (PCM/FLAC/ALAC…) = every lossless ffmpeg encoder
  competes (FLAC -12, ALAC, TTA, WavPack; float PCM only WavPack) and the smallest stays. Never add a lossy
  encoder here. Next to the video, never overwrites (ALREADY_THERE; second click reveals it); temp files
  `<video>.soundN.temp.<ext>`. `ActionsHost.extractAudio`; the work is `back/app/src/audio.rs` (tests there).
- A DONE row whose file is gone (`Job.missing`, not persisted; `QueueHost.checkFiles()` every 3 s while the window
  shows, and at load) looks like a failure: red "El video ya no está en la carpeta", Abrir página + Reintentar
  (user asked).
- Ajustes → Mantenimiento → "Limpiar residuos" (user asked): `findResidue` → confirm (No default) →
  `deleteResidue`. Residue = `Fetch.isLeftover` names (.part/.ytdl/.part-FragN(.part)/.temp.ext; never .fNNN
  intermediates) in videosDir (depth 2), `Fetch.isCookieCopy` in java.io.tmpdir (older than the running fetch,
  `fetchStartedAt`), everything in `.InstaTray-play`. While downloading: skips the running job's destinations and
  files modified < 10 min ago. Space counts 0 for hard links whose video remains. If TCC refuses listing the videos
  folder, `folderUnreadable` says so. Tests clean their temp dirs (`Check.tempDir`).
- Ajustes → Cookies: each row also has a switch to turn the site off (user asked; with or without cookies): setting
  `site.<SITE>=off`, `Prefs.siteOn`; `intake.rs` `handle` skips their links unless `force` (window field, "Descargar enlace
  copiado ahora", control `get`), and the startup notice leaves them out. Named sites only (catch-alls keep their
  own switches).
- Tray menu (user trimmed it): status line, Vigilar portapapeles, Avisar si falla, Descargar enlace copiado ahora,
  Mostrar ventana / Abrir carpeta, Ver registro / Salir. No cookies line, no duplicates of Ajustes or window
  controls; the idle status is "Listo — copia un enlace de video" (not "Vigilando portapapeles", which repeated
  the switch under it).
- `src/JobView.java` — pure presentation rules (filters, row actions, grey status line, footer, empty texts); tested.
- `src/Theme.java` — light/dark palettes; `Mode` = Ajustes "Tema" (Sistema/Claro/Oscuro, setting `appearance`, user
  asked for it); the system appearance is read at startup and every 3 s only while the window is visible.
- `src/Glass.java` — the Liquid Glass skin (macOS 26 style; user asked for "ultra modern", replacing the earlier
  WMP11/Vista skin): frosted bars, pill controls, system accent blue (`ACCENT_LIGHT/DARK`), `sheen()` = soft top light
  + specular rim. Progress shimmer / indeterminate sweep math (tested).
  The 40 ms animation timer runs only while a download row is shown; the list repaints only when a row changes
  (idle window ≈ 0.7 % CPU — keep it that way).
- `test.sh` + `test/*Test.java` (+ `core/test/`) — plain `main` tests (no JUnit), headless. Run `./test.sh` before committing.
  They pass on Windows too (`JAVA_HOME=<a JDK 21> bash ./test.sh` in Git Bash; user asked): what needs macOS/Linux
  prints `SKIP …` instead of failing (to run those too from Windows: copy the tree into WSL and run `test.sh`
  there with a Linux JDK 21 — 477 PASS, 0 SKIP on 2026-12-21) — FetchTest's fake tools (shell scripts; `Check.POSIX`), the shebang reader,
  the Rust tests' fake tools are `#[cfg(unix)]`. Expected
  paths are built with `Paths.get(…)`, never written with "/".
- `src/AeroIcon.java` — procedural Liquid Glass squircle icons (name kept from the old orbs); one `Palette` per `Site` with the same enum name (`AeroIcon.palette(site)`; kept out of the library).
- `src/InstaTrayBar.swift` (→ `Contents/Resources/InstaTrayBar`, built by `swiftc` in build.sh; driven by
  `back/app/src/tray/mac.rs`): the menu-bar item drawn natively (user wanted the least margin: a Java TrayIcon was
  45pt wide; native variable-length item around the 22pt icon = 38pt, the 8pt each side is macOS's own item spacing).
  Line protocol on stdin (`icon` base64 PNG, `tip`, `menu` snapshot, `open` = click it, for capturing the highlight,
  `read` → `clipboard<TAB>b64 text<TAB>b64 html`, `copy <b64>`) / stdout (`click <index>`, `clip`). Must stay
  variable-length: a fixed length drew the click highlight off-centre (user noticed). Restarted if it dies.
  Icon size unchanged (user: "el icono que se mantenga como estaba").
- `back/app/src/autostart.rs` (Java keeps only `Autostart.State/Status` for the window) — Ajustes → Inicio → "Abrir al iniciar sesión" (user asked for it, also to find and remove
  the login entry of another copy). Windows: `Startup\InstaTray.lnk` (same as install.ps1) + scan of the Startup
  folder and HKCU `Run` for anything opening InstaTray.exe or an older copy's InstaTray.jar, via PowerShell
  `-EncodedCommand` (no quoting issues). macOS: `~/Library/LaunchAgents/local.instatray.plist` (`open InstaTray.app`); login
  items added by hand need Automation permission to read, so they are ignored. The switch is on for ON and OTHER
  (another copy); a click on OTHER repoints to the running copy. Never rewritten automatically (a dev build would
  steal it). The macOS half is untested on a real Mac (written on Windows, 2026-12-04).
- `back/app/src/platform.rs` — everything macOS/Windows-specific for the back, pure and tested with the OS as an
  argument: state dir, default videos dir, tool lookup dirs + exe names, PATH for tools, Windows dark mode,
  reveal/open/console commands, winget ids and pip commands. `src/Platform.java` keeps what the front needs.
- `windows/` — sources of the Windows package: `header.cmd` + `install.ps1` / `uninstall.ps1` (UTF-8, no BOM).
  build.sh glues header + script into one `.cmd` each (user asked: no .ps1 in the zip, nobody knows how to open
  them): the header runs the rest of its own file as PowerShell, read as UTF-8; `$env:INSTATRAY_CMD` = the .cmd.
  Zip layout: only `Install InstaTray.cmd` at the top (obvious what to click; it says to unzip first when run from
  inside the zip), `files/` = `InstaTray.exe` (the back, cross-built with `x86_64-pc-windows-gnu` + Homebrew
  mingw-w64), jar, `AeroIcon --ico`, `Uninstall InstaTray.cmd`. install.ps1 writes `java.txt` (javaw's path) next
  to the exe; shortcuts start the exe. File names and script comments in English (user asked); the messages follow the app's language. The scripts are never run as
  .ps1 files. Result: `dist/InstaTray-Windows.zip` (git-ignored). Parse-check: `pwsh` is installed via Homebrew.
- `src/launcher.sh` → `Contents/MacOS/InstaTray`: checks Homebrew/openjdk/yt-dlp/ffmpeg/deno, `brew install`s what is
  missing (log: `setup.log`; openjdk is still needed for the window), then starts `instatray-back` detached with
  `INSTATRAY_JAVA` set. No Homebrew → dialog + `setup.command` in Terminal (official
  installer needs the admin password). Test hooks: `INSTATRAY_FORCE_INSTALL="deno"`, `INSTATRAY_FAKE_NO_BREW=1`.
- `src/setup.command` → `Contents/Resources/`: installs Homebrew + requirements, reopens the app.
- State in `~/Library/Application Support/InstaTray/`: `settings.properties`, `jobs.tsv` (last 200, unfinished jobs
  resume on start), `downloaded.txt`, `instatray.log`. (The filtered cookie copy is a temp file Fetch deletes after each download.)

## Build / run
- `./build.sh` — compiles `core/src` + `src` (no Maven) with Homebrew JDK (`/opt/homebrew/opt/openjdk`), renders icon,
  `cargo build --release` of `back/` (→ `Contents/MacOS/instatray-back`; also the Windows exe), builds and ad-hoc signs
  `InstaTray.app`, copies it to `~/Applications/InstaTray.app` and symlinks `~/Documents/InstaTray.app` there.
  **Never run the app from the repo** (it is inside ~/Documents): macOS silently refuses such an app every hard link
  touching ~/Documents (EPERM, no prompt; writes still work), which broke "Ver" (2026-12-26; the identical bundle
  outside Documents works). Diagnose with control `playable FILE`.
- Signing (user approved, 2026-12-26): build.sh signs with the self-signed "InstaTray Local Signing" identity in the
  login keychain (code signing only, 10 years, key usable by /usr/bin/codesign only; untrusted is fine for codesign),
  so macOS keeps the Downloads/Documents permissions across builds (designated requirement = identifier +
  certificate leaf). Without it, ad-hoc: every build is a new app and TCC asks again, blocking the thread that
  touched the folder until answered. To recreate: `openssl req -x509` with EKU codeSigning → pkcs12 →
  `security import … -T /usr/bin/codesign`.
- Quit the running copy first: `pkill -f instatray-back` (only when control `queue` answers exactly `running`).
- Rust: rustup's toolchain (`export PATH="/opt/homebrew/opt/rustup/bin:$PATH"`; build.sh/test.sh find it), workspace
  `back/` = `engine`, `app`, `icon`. `cargo test --workspace` and `cargo clippy --workspace --all-targets` (also with
  `--target x86_64-pc-windows-gnu`) clean before committing; test.sh runs the tests.

## gallery-dl specifics
- Run with `-o output.mode=terminal -o output.shorten=false -o downloader.progress=0`: pipe mode prints no progress
  and terminal mode would truncate paths to 80 columns. Output is read with `Fetch.readSegment()` (splits on `\r` and `\n`).
  Lines: `  /path` = file starting (→ destinations + tooltip name), ` 45%  1.2MB 300kB/s` = progress,
  `✔ /path` / `* /path` = saved, `# /path` = already there.
- `--filter` keeps only video/animation extensions (zip = Pixiv ugoira, `--ugoira mp4`); non-mp4 results go through
  `Fetch.toPlayableMp4()` (ffmpeg → H.264/AAC). Filename `{category}_{id}{num:?_//}.{extension}`.
- Pixiv needs `gallery-dl oauth:pixiv` once (token cached by gallery-dl); no menu item (user removed it): the first Pixiv
  download failing for lack of a token opens Terminal (`toolsetup.rs` `connect_pixiv`, once per session).
- Deliberately NOT supported (re-host others' work without permission): Kemono, Coomer, nhentai, ExHentai, Hitomi,
  manga aggregators, boorus. Never add `generic:impersonate` / anti-bot workarounds, and don't reuse
  `cf_clearance`/browser cookies or impersonation to get past Cloudflare or similar blocks.

## Catch-all sites
- `Links.otherCandidates()` picks URLs no rule matched and whose host isn't a named site's (so profiles/channels/live
  pages of named sites stay ignored), skipping bare home pages; max 5 per clipboard change.
- `intake.rs` (`links_in`) → `Probe.links()` runs `YT_DLP_PROBE` / `GALLERY_DL_PROBE` with each formula's own Python (shebang of the
  Homebrew script, `-I`), cached per URL. yt-dlp: first suitable extractor (as yt-dlp picks), not Generic, `working()`,
  `_RETURN_TYPE` "video", or "any" without playlist/user/channel/tab/… in its name. gallery-dl: category in
  `CREATOR_PLATFORMS` and a single-post subcategory. Never widen gallery-dl past creator platforms (policy below).
- Keys: `ytdl:<ExtractorKey>:<id>` (id = `get_temp_id`, else URL hash) and `gdl:<category>:<url>`; `Link.label()`
  shows the extractor/category. Cookies by registrable domain (`Links.baseDomain`, `Cookies.forDomain`).
  `OTHER` adds `--playlist-items 1:10`.
- `EMBED` ("Video embebido", setting `embeds`, default off, user asked for it to study generic embedded-video
  downloads): URLs whose first suitable yt-dlp extractor is Generic (probe prints `*`, kept in `genericUrls`, checked
  after gallery-dl). Key `embed:<host>:<url hash>`. Prints `FOUND …` (app's `Format.found()`, translated) into "Qué pasó".
  No-video/404 results fail silently (no notification). No site-specific workarounds; never tailor it to piracy
  sites.
- Pasted HTML (`Links.looksLikeHtml`: page source in the plain text, or the `allHtmlFlavor` of a rich copy via
  `readClipboardHtml()`): `Links.pageVideos()` → media (video/source, og:video, JSON-LD contentUrl, .mp4/.m3u8/.mpd URLs,
  JSON-escaped too, relative paths, `data-video`/`data-hls-src`… attrs, player configs `file:`/`hls:`/`videoUrl:` also
  inside `&quot;`-encoded `data-setup`) + players (iframe/embed, embedUrl, Plyr youtube/vimeo ids) + canonical page.
  Quality lists (`sources: [...]`, `<source size=…>` in one `<video>`, `_720p`/`_1080p` URL twins) keep only the best,
  manifests first; relative URLs resolved with `<base>`/canonical.
  `pageLinks()`: media may go Generic (EMBED) even with `embeds` off; players only via real extractors unless
  embeds/force; canonical URL only as fallback. Page source replaces the plain-text scan (otherwise every css/js URL
  would be probed). blob: URLs and `NOT_VIDEO` extensions
  (images/audio/css/js/subtitles; JSON-LD contentUrl also names images) skipped. No Referer/anti-bot tricks.
  No real/headless browser to fetch the "real" video from pasted HTML (same bypass). Instead: EMBED 403 → permanent "no deja bajar este video fuera de su página" and `Job.page` (8th TSV column) keeps
  the pasted page, which the row's "Abrir página" opens so the user can save it by hand.
- Window link field (`IntakeHost.submit`) and tray "Descargar enlace copiado ahora" call `intake.rs` `handle(text, force=true)`:
  re-download allowed and EMBED allowed even with `embeds` off (`linksIn(text, embeds || force)`). Control channel `get TEXT` does the same.

## Windows
- Windows support added 2026-10-26, never tested on a real Windows (no Windows VM available): keep the logic in
  `Platform` with unit tests, and preview with `java -Dos.name="Windows 11" … DownloadsWindow --preview DIR`.
- Tools: Java/Python/ffmpeg/deno via winget (`windowsTools()`); yt-dlp + gallery-dl in the app's venv
  `%LOCALAPPDATA%\InstaTray\tools` (pip), because the catch-all probes import their Python packages — the standalone
  .exe builds can't run them. `libraryPython()` = the venv's python.exe on Windows. Never use the python.exe under
  WindowsApps (Store alias); `findWinget()` checks that alias explicitly (file checks may not see it).
- Tool processes get `PYTHONUTF8=1` (gallery-dl's "✔" and non-Latin titles), PATH joined with ";".
- Notification-area icon = `back/app/src/tray/windows.rs` (`Shell_NotifyIconW` on a hidden window, message loop on
  the main thread, `TrackPopupMenu`, balloon notifications, clipboard sequence number checked each second;
  double-click opens the window); folder picker = JFileChooser (FileDialog can't pick folders); system
  LookAndFeel only on Windows.
- `REVEAL` label "Mostrar en carpeta" ("Mostrar en el Explorador" was cut off in the button column).

## Adding a site
1. `Site` entry in `core/` (engine, label, yt-dlp filename template, cookie-file keys — keys with a dot must start the file name —,
   cookie domains). Only creator-owned platforms or video sites; never re-upload aggregators.
2. `AeroIcon.Palette` entry with the same name (glass colors only, no logos); check `--palettes` sheet.
3. `rule(...)` lines in `Links.RULES`: match only single video/post URLs (never profiles/channels/live), key = prefix:id,
   url = clean canonical URL. Add positive and must-ignore samples to `core/test/…/LinksTest` and run it.
4. Check yt-dlp has an extractor (`yt-dlp --list-extractors`) and try a real public URL with `--simulate`.

## User preferences (product decisions)
- **As silent as possible**: starts with no window (tray only); success never notifies; only final failures notify
  (toggle "Avisar si una descarga falla"); transient failures are retried silently (configurable 0–5 times, delay
  10s/30s/1m/5m growing linearly). Permanent failures (live, no video, login/cookies, no yt-dlp) are not retried.
- The window opens only on explicit request: tray menu, or a second launch of the app.
- Links the watcher skips stay silent but not invisible: `JobView.Notice` is a card above the filter chips
  (`NoticeBanner`: site tile, bold `headline()`, grey `detail()` = site · earlier download's title, else id; plain
  pill action + quiet ✕; the old bare text line with a blue link looked ugly, user said) (in history → "Bajar de nuevo"; on the clipboard at startup → "Descargar"), until answered or another link arrives. Nothing is ever overwritten: a re-download with the files present ends as "Ya estaba en la carpeta" (`JobView.ALREADY_THERE`, no announced destination). A new download of a link replaces its finished rows.
- One window only (user chose it): rows with text+icon buttons of equal width in a fixed column, filter chips,
  every row fills the same grid (user asked for it to "feel complete"), left to right: icon-only ⋯ (Acciones), icon-only `dismiss`
  (✕ cancel/remove, 🗑 delete; tooltip names it), blue `primary` (none while downloading), plain `secondary` flush
  with the window edge (user moved the icon column left for that); the toolbar's Descargar/Ajustes sit exactly over
  the blue/plain columns. Also:
  "borrar todas" as discreet footer text that depends on the filter (a red standalone button was rejected).
  🗑 on a finished row (user asked, 2026-12-26): first click = "Borrar archivo" (`DELETE_FILE`, confirm, No by
  default; the row stays as gone), next click = "Borrar de la lista" (`DELETE`, confirm, Yes by default); the Delete
  key also confirms. Footer "Borrar/Quitar todas" never delete files. Follows system light/dark mode unless Ajustes → Tema fixes one.
- Tray tooltip: live "Site · title — 45% · 2.1 MB/s · quedan 0:12 · +N en cola" (`tooltip()`, throttled
  `refreshTooltip()`); yt-dlp gives title/speed/eta via `--print before_dl:TITLE …` (+ `--no-simulate`) and the
  progress template; back to "sin descargas" when idle.
- Tray badge: **1 pending → download percent with a small superscript "%"** (badge text "45%"; `drawBadge` keeps the
  digits full size); **≥2 pending → pending count, no "%"** (`9+` cap). The "%" is what tells the two apart. The fill level always shows the
  current download's progress (washed-out tile filling with saturated color bottom→top, meniscus line).
- Idle in the menu bar = only the download arrow (`renderTrayArrow`, user asked: "como el standard"), sent as a template image so macOS tints it; no native helper (AWT, Windows) → the aqua tile, since a fixed white arrow vanishes on a light bar.
- Every other icon variant is a Liquid Glass squircle tile (superellipse, top-left light, rim one even white all around — user asked). Idle = aqua tile +
  white download arrow (also the .app
  icon). Busy = active site's palette. Instagram (multicolor, yellow-orange bottom → violet-blue top) and YouTube
  (flat single-tone red) must stay clearly distinct at 22pt. Site colors only, never logos.

## Idle cost (user: "que apenas se sienta en RAM y CPU")
Measured idle, window closed, 2026-12-26: Rust back **5.5 MB physical footprint**, 7 threads, 0 % CPU (the Java back
it replaced: 64 MB, 21 threads) + the Swift helper ~10 MB. Keep it so:
- No windows in the back at all (they are the front's, Java, started only when asked or with `frontAtStart`).
  The front's JVM flags (in `frontlink.rs`): SerialGC, -Xmx256m, Min/MaxHeapFreeRatio 10/30, TieredStopAtLevel=1,
  AutoCreateSharedArchive (`instatray-front.jsa`). A front with its window open ~128 MB (IOSurface/Java2D) —
  "Cerrar interfaz" gives all of it back. In the front, `back-link` is non-daemon while it waits hidden.
- Clipboard: the Swift helper checks `NSPasteboard.changeCount` each second and prints `clip` (once at start too);
  `intake.rs` `poll` reads the clipboard (helper `read`) only after one. Windows: `GetClipboardSequenceNumber` each second.
- The worker waits on `Pending`'s condvar with no tick: until notified (enqueue/resume/tools done) or the next
  retry's `notBefore`. Published dates are looked up one at a time, only while idle.
- The window's 500 ms poll stops when hidden, restarts in `show()`.

## Hard-won constraints (do not regress)
- **Launcher must detach the back** (`nohup … &`), never `exec` (from the Java days: on macOS 26 a java process that
  *is* the bundle process never got its NSStatusItem shown; the item is the Swift helper's now, but keep it detached).
- **TCC prompts block the thread that touches the folder** (the first access to ~/Downloads or a hard link in
  ~/Documents from a new binary): never on the tray's thread or the control/channel thread — the Rust back's first
  run asked for both (2026-12-26).
- Because the launcher exits, single-instance is enforced in-app via the loopback port 48623 (`channel.rs`).
- **TCC**: this app cannot *list* `~/Documents` (neither can its child `find`), but files can be created/deleted by
  exact path. Partial cleanup on cancel therefore deletes the paths yt-dlp announced (`[download] Destination:`)
  plus `.part`/`.ytdl`, after `Fetch.killAndWait()` — a dying yt-dlp re-creates the `.part` if you delete too early.
- Never touch `~/Downloads` on the EDT: the first access triggers the TCC prompt and blocks the UI thread.
- `--print after_move:filepath` implies quiet mode, which hides progress: keep `--no-quiet --progress --newline` and the
  `PROG downloaded total` progress template. Video+audio formats download as two files: weight 90/10 (`instatray.core.Progress`).
- Pass yt-dlp a *filtered copy* of the cookies (`Fetch` writes it with `Cookies.writeDomain`): only the site's domains. Never print cookie values.
- "Copiar enlace" uses `copyToClipboardSilently()` (sets `lastClip`) so the watcher doesn't re-download it.
- `.app` launched from Finder has a minimal PATH: binaries are resolved from `platform.rs` `bin_dirs` explicitly.
- Keep `-S vcodec:h264,res,acodec:aac` + `--recode-video mp4` (QuickTime on Apple Silicon can't play AV1/VP9/webm; recode only
  runs when the file isn't mp4 already), `--no-playlist`, `--match-filter !is_live`; channel/live URLs never match.
- Requirements are installed automatically (user request). In-app: `toolsetup.rs` `ensure_tools` (missing tools) and a weekly
  `brew upgrade yt-dlp`; both go through `runInstall()`, which holds the queue (`Gate.hold` → `toolsBusy`) so the worker doesn't start downloads.
  `HOMEBREW_NO_AUTO_UPDATE=1` on every brew call; upgrades refresh explicitly. `upgradeSteps`: `update`, `outdated`, `deps`, `fetch` run with the queue going (a bottle took 9 min once and the rows just said "en cola"), only `upgrade` holds it; rows and tooltip then say so (`toolsBusy`). Never `fetch --deps`: it brings build deps (llvm, rust: ~700 MB).
- The front is compiled with `--release 21` so any recent Homebrew openjdk runs it; the launcher resolves java via `brew --prefix`.
- YouTube needs `deno` on PATH and the user's YouTube cookies (without them YouTube answers "confirm you're not a bot").
- X without cookies: yt-dlp's "No video could be found in this tweet" is X hiding a sensitive post's video from a
  guest → `Fetch.follow` turns NO_VIDEO into LOGIN_NEEDED for `Site.X` when the request has no cookies (user's posts
  said "no video" after the x.com cookie file left Downloads).
- macOS "Ver": QuickTime is sandboxed (`assets.movies.read-write` + user-selected files only). Opened by this app
  (java, `open`, Desktop.open) a file in ~/Documents was denied (no permission to pass on) → "not compatible";
  asking Finder via AppleScript is refused too ("(null) does not have permission"). `Opener.playablePath()` hard-links the
  file into `~/Movies/.InstaTray-play/` (same inode, no space; emptied on each use) and opens that. Other volumes /
  link failure → the original path.
- `Failure.classify` reads the whole output, not just the last line: an Instagram carousel of photos fails item by item ("No video formats found!") and ends with "[download] Finished downloading playlist", which alone read as a failure worth retrying (Unichat tried one for days). Every `ERROR:` saying no video formats = `NO_VIDEO_IN_POST` (`FetchTest` "photosOnly").

## Verifying without screen-recording/accessibility permissions
`screencapture` works since 2026-10-26 (permission granted): `screencapture -x -R X,0,W,30 out.png` with X/W of the
menu-bar item from the Swift CGWindowList list below (2 px per point). System Events may still be denied. Also:
- **Control channel** (loopback 48623, one line): `printf 'queue\n' | nc -w 3 127.0.0.1 48623` →
  `running | yt:ID Descargando 38% | …`. Also `tooltip`, `get TEXT`, `pause`, `resume`, `top KEY`, `cancel KEY`,
  `remove KEY` (out of the list, like the row 🗑 / "Quitar"), `notice` / `accept` (the window's notice line),
  `front` (connected/none), `closefront`, `playable FILE` (Ver's ~/Movies link), `menu` (opens the menu-bar menu, again closes it: capture the
  click highlight); an empty line shows the window.
- **Window renders**: `java -cp build/test-classes DownloadsWindow --preview DIR` (light, dark, Fallidas filter,
  Detalles, empty) and `SettingsDialog --preview DIR`, after `./test.sh` compiled them. Read the PNGs.
- **Log**: the tray's `refresh` logs `Tray icon -> PALETTE:badge:fillStep`; cleanup logs `Deleted partial …`.
- **Swift CGWindowList**: layer-25 windows = menu-bar items (count with app running vs. not; all are owned by
  Control Center on macOS 26); windows owned by the front's java pid = app windows (check `onscreen`).
- `Links.find()`, `Cookies.find()`, `Cookies.writeSite()`, `Fetch.command()` are public static → testable headless with a tiny main.
- Clean up after tests: test videos in the videos folder, their keys in `downloaded.txt`, their rows in `jobs.tsv`.

## Languages (Spanish + English)
- `src/Lang.java`: code writes the **Spanish** text through `Lang.t("…")` / `Lang.f("… %s", x)`; the Spanish text is
  the key of its English line in `lang/en/<Source>.tsv` (one table per source file, `spanish<TAB>english`, same
  %-placeholders; build.sh/test.sh concatenate them into `en.tsv` on the classpath). `Lang.key("…")` marks a literal
  translated later where it is shown (enum labels, PillButton labels); `Lang.text/tip/upper/item` remember the key so
  `Lang.relabel` redoes them when the language changes (live, no restart). `Lang.ordinal(n)`; plurals = two keys.
- The Rust back uses the same tables (`back/app/build.rs` concatenates them into the binary): `lang::t("…")`,
  `lang::f`, `lang::key`. LangTest scans `back/app/src/**/*.rs` too (up to `#[cfg(test)]`).
- `LangTest` fails on any `Lang.*("…")` literal without an English line, unused lines, or placeholder mismatches.
  Every new UI string must go through Lang and get its English line.
- Ajustes → Apariencia → Idioma (setting `language`: system/es/en; Sistema = Spanish only if the system's first
  preferred language is Spanish). Lang is Spanish until `Lang.set`, so tests and previews are Spanish unless they
  `Lang.force(true)`; the dark --preview renders are English.
- Job.message is saved in the language it was created in and shown through `Lang.t`, so exact table entries convert.
- launcher.sh / setup.command / windows scripts pick the language the same way (settings file, else system).

## Conventions
- Code, comments, logs in English; UI strings in Spanish + English (Lang); README in Spanish.
- Preview sheet of icon states: `java -cp <classes> AeroIcon --preview out.png` (copy to `icon-states.png`).
