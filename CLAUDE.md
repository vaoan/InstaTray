# InstaTray — notes for Claude

macOS menu-bar app (all Rust: back + window in Slint; see "Back and front"), also Windows (notification area; see "Windows" below), that watches the clipboard for video links of 30 sites (`Site` +
`Links.RULES` in the engine library `core/`) and downloads them through its own ordered queue with one of two engines
(`Site.engine()`): yt-dlp for video sites, gallery-dl for artists' own platforms (Pixiv, FANBOX, Fantia, DeviantArt,
Misskey, Mastodon). Two catch-all sites (`OTHER` = yt-dlp, `OTHER_GALLERY` = gallery-dl limited to
`Probe.CREATOR_PLATFORMS`) take any other URL the libraries accept; see "Catch-all sites" below. Each site uses the newest `*cookie*.txt` in
`~/Downloads` whose name mentions it (`Cookies.find`). Output: one folder, default `~/Documents/Videos`, user-changeable,
optional per-site subfolders. History keys are `ig:`, `yt:`, `x:`, `twclip:`, `twvod:` + id.
User-facing docs (Spanish) are in README.md — keep it in sync with every feature change.
README layout (user asked, 2026-12-30): first what it is / what for / install (from Releases, both systems) / use /
how it works (a mermaid diagram) / "proyecto personal" (0BSD, anyone may use and modify), then "Referencia" with every
detail; the test log sits in a `<details>`. `docs/icono.png` = `instatray-icon iconset` 256 px, `docs/ventana.png` =
the `--preview` render `downloads-light.png`: regenerate them after a change of look.

## Back and front (two processes; user asked, 2026-12-26)
The user wants the interface fully closable with everything still working, and asked for the most memory-efficient
language for the part that always runs: **the back is Rust** (`back/`, 2026-12-26, switched in one go — user chose
"De una vez"; the Java back was deleted). **The front is Rust + Slint too** (`back/window`, 2026-12-26, user: "si,
hazlo todo. no prototipos. trabajo final"; must work on both systems): the Java/Swing front was deleted, users need
no Java at all. Java is left only as a developer tool for the `core/` library (Unichat) and test.sh (core tests +
java parity). Keep the channel language-neutral and documented.
- **Complete separation** (user asked, 2026-12-27: "completa separacion de back y front"): three crates, and the back
  and front never depend on each other. `back/shared` (`instatray-shared`) = only what both read: `channel` (port,
  `loopback`), `ops` (`Op`, `Event`: every op/event name; a test checks `Op` against PROTOCOL.md's table), `wire`
  (every shape as writer `x` + reader `read_x`, each with a round-trip test: `hello`/`read_hello`, `request` + its
  fields, the replies (`reply`, `found`, `tools`, `progress`, `end`, `error`), `State`/`state`/`read_state`, `job`
  (an `Obj`)/`read_job`/`read_job_id`, `filter`, `note`/`read_note` = the back's notes in Detalles; the field readers
  are private), `message` (`Message`: Spanish template + args, see below), `replies` (answers' data:
  `Inspection`, `AudioResult`, `CookieRow`, `Residue`, `Freed`, `AutostartState/Status`), `job` (`JobState`,
  `Status`, `Filter`, `Notice`, `Row` = id + link + created + state, what crosses the channel; no persistence),
  `query` (`Request`, `run` over `Row`s, `Sort`, `Menus`, `parse`), `prefs` (`Prefs`, `Values`, `read`, `key`
  constants, `value` parsers, `Props`, `Store`, `Prefs::apply` = the front's "set"; no disk, no logging), `lang` (+
  `english_for_choice`: system language read once), `names` (+ `shorten`, `keep_end`), `time` (`format_local`,
  `format_day`, `day_starts`, `parse_yyyymmdd`, `Zone`; jiff lives only here), `paths` (`home`, default videos dir),
  `b64` (the thumbnails' PNGs in `wire::thumbnail`; the app re-exports it).
  Every enum that crosses the channel is a `channel_enum!` (lib.rs: `VALUES`, `name()`, `parse()` → Option). The app re-exports `message, ops, query, replies, wire`; its own `channel`, `job`, `lang`,
  `names`, `prefs`, `time` re-export the shared module and add the back-only parts (`bind`/`claim`/`serve`;
  `Job`/`JobRef`/`ordered`/`Job::row`; language listeners (the tray's); `job_name`, `cookie_source`, `one_line`;
  `BackPrefs` (`out_dir`, `quality_for`), `prefs::follow` (logs changes, applies the language), `on_off`,
  `back_key::UPGRADED_AT` (`upgraded_at`/`set_upgraded_at` over a `Store`: not a choice, the window never reads it); `local_stamp`,
  `properties_stamp`), so its code still says `crate::job`. `log`
  is the app's alone. The window depends on shared + engine + icon; the app only as a dev-dependency
  (`window/tests/channel.rs`). Back-only parts stay in the app: `settings.rs` (`Disk::in_dir(state_dir)` store + the .properties file),
  `jobline.rs` (jobs.tsv lines), `channel.rs` (`claim`/`serve`/`Handoff`), `hosts.rs` (the host traits),
  `autostart.rs`, `platform.rs`. **The back sends data, never window texts**: the window words the search summary
  (`query_view::summary_line`), the folder label (`settings_view::videos_folder_label`), the cookie line
  (`settings_view::cookies_summary` from `cookieRows`), the residue result (`freed_text`), the notice button
  (`view::notice_action`), and every `Message`: a row's `message` and the `installTools` progress are data
  (template + plain/path/nested-message args), worded by `Message::text()` where shown, so a language change
  re-words them live; the back words them only in its own notifications and log. The front never touches the disk
  either (pickers start where told, no `is_dir`; the cookie picker starts in the folder of the file `cookieRows`
  reported, else wherever the system panel was).
- **Back** = `instatray-back` (`back/app`, bin name differs from the `InstaTray` launcher: APFS is case-insensitive):
  menu-bar item + menu (user: the icon stays with the back), clipboard, queue, downloads, choices, history,
  notifications. Never builds a window. `frontlink.rs` owns the front: starts `instatray-window [--show]` from its
  own folder (`command_in` over `platform::window_exes`: macOS `Contents/MacOS/instatray-window`; Windows
  `InstaTrayWindow.exe`, else cargo's `instatray-window.exe`; no `--port`, both default to 48623), takes its connection (`channel::Handoff`), sends
  `show`/`quit`; deletes the old Java front's `instatray-front.jsa` at start. `backlink.rs` answers one connection
  from `Back` = the four hosts + `Prefs` (submits run in order on one thread per connection).
- **Front** = `instatray-window [--port N] [--show]` (crate `instatray-window`, lib `instatray_window`; also
  `--preview DIR` = headless PNGs, `--settings` / `--actions ID` = open those windows by hand). Holds no state; exits
  when the connection closes. Modules in `back/window/src` (the Java class each replaced in parentheses):
  - `front.rs` (Front): process, connection, `show`/`quit` events, window closing; `remote.rs` (RemoteHost): channel
    client (requests, replies by id on a reader thread, callbacks on the UI thread via `Dispatch`), the
    `query::Request` (chip/search/menus sent with each `state`), `Remote::offline` for previews; `mirror.rs`: the
    `Mirror` of the back's rows (read through `Remote::with_mirror` / `job` / `paused`, `Mirror::by_key`). The window
    has no wire module of its own: it reads the shapes with `instatray_shared::wire`. The choices are the back's own `Prefs` (`remote.rs` `sent_prefs`): `remote.rs` `reload`
    (`prefs::read` + the state's `watching`, then `Prefs::replace`) from each `state`, a change shown at once and sent as `set` by its `on_change` listener (no second copy of the keys).
  - `view.rs` (JobView: row buttons, grey line, chips, footer, notice texts, the two-step trash; pure,
    tested); `query_view.rs` (`summary_line`, the line over the list); `words.rs` (ordinals; Detalles worded:
    raw `FOUND` lines and the back's `wire::note`s);
    `selection.rs` (by id; click / ⌘-Ctrl-click / Shift range); `downloads.rs` (DownloadsWindow + JobRows' mouse).
  - `settings.rs` + `settings_view.rs` (SettingsDialog: behaviour / pure texts), `actions.rs` + `actions_view.rs`
    (ActionsDialog), `placement.rs` (centred over the downloads window, capped at the screen height, `raise`).
  - `frame.rs` (what the three windows share: `dress`/`follow` = palettes, icon, language + theme; `Frame` trait
    (each window's `Theme` and `WindowState` globals, where the keyboard goes after the sheet) + `Sheet`/`on_yes` =
    the yes/no sheet; `fit` = Ajustes/Acciones as tall as their content, capped at the screen; `show` = show or log;
    `update` = every list property set after a state (a new model only when the content differs: no repaint for
    nothing); `Language` = per window, says once that its Rust-built texts must be re-worded after a language change), `look.rs` (language), `motion.rs` (the system's
    reduce motion, asked of AppKit / `SystemParametersInfoW`: the front runs no process), `theme.rs` (Theme palettes, tested), `glass.rs`
    (the shimmer/sweep phase clock; the positions are computed in widgets.slint), `tiles.rs` (site
    tiles + app icon from the `instatray-icon` crate, made once per site), `pickers.rs` (`rfd` native dialogs + the
    two Ajustes choices they set),
    `preview.rs`.
  - `back/window/ui/*.slint`: `app` (entry), `theme` (globals Theme/Glass/Fonts/Grid/Anim/FocusTrack, set per window),
    `glyph`, `widgets` (PillButton, IconButton, Switch, Chip, Choice, MenuList, Field, ProgressBar, GlassScroll),
    `rows`, `notice`, `confirm` (`Sheet` = the card every sheet shares: scrim, keys, icon, headline, two buttons; ConfirmSheet on it,
    `yes-default: false` → Enter = No; LinkSheet on it = the downloads window's paste-a-link sheet; `WindowFrame` = WindowKeys +
    ConfirmSheet of all three windows; the `WindowState` global = what every window shares with Rust: app icon,
    sheet, close, Ajustes/Acciones' fit size — Slint exposes to Rust only what a window declares itself, never what
    it inherits), `downloads`, `form` (cards/option rows of Ajustes and Acciones, `FormWindow` = their window base),
    `settings`, `actions`. The .slint files only paint; behaviour is in Rust (tab keys too: `tab-picked`/`tab-step`
    → `view::step`).
  - Renderer: Slint 1.19 **software renderer on winit** (femtovg measured heavier: 61 vs 43 MB); system font via
    fontique, nothing embedded. macOS: activation policy Accessory (no Dock icon).
  - Slint license = Royalty-free 2.0: Ajustes → General → last card "Acerca de" shows `AboutSlint` (**required by
    the license, never remove it**). Its logo follows the system appearance (Slint's palette), not Ajustes → Tema.
  - Not modal (Slint has no modality): Ajustes and Acciones are separate windows, one of each; opening again raises
    it (Acciones switches to the row asked for last). Pickers block the UI thread while open.
- Channel = **`PROTOCOL.md`** (the contract: JSON lines on loopback 48623; both sides write and read the
  shapes with `back/shared/src/wire.rs`; the window in `remote.rs`/`mirror.rs`). Any change to what crosses it goes
  into PROTOCOL.md + `shared/src/wire.rs` (writer + reader + round-trip test) + the window's tests. One hello
  handoff: `BackLink::accept` (frontlink, fake_back, tests). `submit` / `submitCopied` are always answered `{"found":bool}`; an
  `error` reply ends any request. `remote.rs` tests (`talks_to_a_back`) run the
  client against a fake listener; `back/app/examples/fake_back.rs` (real channel code, fake hosts, text commands to
  inspect it; test.sh builds it) is for live checks: `back/target/debug/examples/fake_back 0` prints its port, then
  `instatray-window --port N --show`. A connection whose first line is `{` + hello is the front; anything else is
  the old one-line text command (each connection read and answered on its own thread: a silent client or a command
  stuck on a TCC prompt must not stop the channel; a `{` line that isn't a hello is logged and dropped).
  `set` keys = settings.properties keys (shared `prefs.rs` `Prefs::apply`/`snapshot`) + `paused`.
- Hidden front at start when `frontAtStart` (Ajustes → Inicio → "Cargar también la ventana", default OFF since
  2026-12-26: user chose memory over an instant window); "Mostrar ventana"/second launch/Windows double-click →
  `show` event or a new front with `--show`. Menu: "Cerrar interfaz" (`quit` event; also control `closefront`) and
  "Salir del todo". Front stderr → `front.log`. The window is built on the first `show` (until then: an event loop +
  a thread on the socket). Closing the window (red button, ⌘W) ends the front too (user asked, 2026-12-26: "cierra
  la interfaz, esa es la idea"), except with `frontAtStart` on, where it only hides (`front.rs` `close_window`).
- macOS won't let the front (started in the background) take focus: `placement::raise` = winit AlwaysOnTop + focus,
  400 ms later visible + focus again + Normal level (the very first ordering-in right after launch can be lost).
- Pickers (folder, cookie file) run in the front (`pickers.rs`) and set the pref.
- Windows: same design (`InstaTray.exe` = the back, `InstaTrayWindow.exe` = the front, both GUI subsystem);
  tried on a real Windows 11 (2026-12-28, see "Windows").

## Engine in two languages (user: "Mantener ambos iguales", 2026-12-26)
The engine exists twice and must stay identical: Java `core/` (published for Unichat, below) and Rust `back/engine`
(crate `instatray-engine`, what the app uses). **Every engine change goes into both**, with tests on both sides.
- Same names in snake_case (`links::find`, `cookies::for_link`, `fetch::run`, `probe`, `progress`…), same constants
  and reason strings. Cancel = `Cancel` token (mutex + condvar; `fetch::run` clears it on CANCELLED) instead of
  Java's interrupt; `Listener` is `&mut dyn`; tool trees are killed as a group (Unix) / `taskkill /T` (Windows).
  Rust's `probe::links(urls, with_embeds, &Cancel)` takes a `Cancel` (answers received before it stay cached);
  Java's has none. Both: the tools' stdin is empty (Java `Processes.builder`), `media`'s `run_quietly` stops
  reading 2 s after the command ends.
- The engine's public items mirror Java's (`lib.rs`: add, never narrow or rename). Paths: `Cancel`, `Engine`, `Link`,
  `Quality`, `Site`, `is_executable`, `no_window` from the root; `fetch::{Request, FetchResult, Listener, Outcome}`,
  `probe::Probe`, `progress::Progress`, `links::PageVideos` by module; `Tools` both. `util.rs` (`lock`),
  `jre/uri.rs` (the URI port). `fetch::upload_date` / `author` take `&str` (`""` = Java's null).
- Java regex features the `regex` crate lacks (look-around) are hand-written; `jre.rs` translates the rest to Java's
  ASCII `\s \d \w \b`. `java.net.URI` resolution is ported.
- Parity: `back/engine/tests/java_parity.tsv` (1,164 cases: links, candidates, hosts, keys, page scans, URL
  resolution, qualities, progress, cookie names, leftovers, dates, the `Site` table, command lines, failure
  reasons, the tools environment) is generated from the Java library by `JavaParity.java` next to it and checked by
  `back/engine/src/java_parity.rs` (a test module: it reaches private `failure::classify`); test.sh's "java parity" step regenerates it from
  the Java library and fails if it differs from the committed file (regenerate it after a Java engine change).
- Enums: `named_enum!` (engine: `Site`, `Engine`, `Quality`, `Outcome`) and the icon's `palettes!` generate the
  variants, `values()` and `name()` from one list (apart from shared's `channel_enum!` on purpose: Java's names,
  a palette's, the channel's; the crates don't depend on each other). One byte reader: `jre::Pieces` (with or without CR-LF folding).
- Known Java bugs kept in Java (Rust differs on purpose): `Links.shortKey` throws on `ytdl:x`/`embed:x`/`gdl:x`;
  `Processes.killAndWait` doesn't force-kill children that ignore TERM after the parent exits; Probe's timeout kills
  only python, not its children.

## Engine library (`core/`, package `instatray.core`)
The download engine is a separate library that depends on nothing but the JDK (no AWT/Swing, no UI
texts or icons: those are the app's). Unichat (another app of the user's) uses it through JitPack, so its public API is a contract: add,
don't rename. Texts are English/tool words; the app translates (`names.rs` display/label/folder_name, the `Fetch.*`
reason constants mapped in `queue/reasons.rs` `reason_message`).
- `Site` (+ `Engine`): engine, label (catch-alls: "Other sites"/"Embedded video"; the app's Spanish names and
  subfolders come from `names.rs` `folder_name`), yt-dlp template, cookie keys/domains, `Site.named()`.
- `Link` (`site, key, url`; `libraryName()` = extractor/category of catch-alls). `Links` — `RULES`, `find`,
  `otherCandidates`, `pageVideos`/`PageVideos`, `bestQualities`, `resolveUrl`, `host`, `baseDomain`, `shortKey`.
- `Cookies` — `find(dir, site)`, `forDomain(dir, domain)`, `forLink`, `domainsFor`, `writeSite`, `writeDomain`,
  `lineIn`. The folder is a parameter (InstaTray passes `~/Downloads`).
- `Probe` — the catch-all probes (`links(urls, withEmbeds)`, cached); the app gives it the Python per tool
  (`toolsetup` `library_python`: Homebrew shebang via `Probe.shebangPython`, or the Windows venv), its env and its log.
- `Tools` — paths of yt-dlp / gallery-dl / ffmpeg (null = missing) + `environment()` (the app's: `toolsetup` `tool_environment`; the default, in both languages, puts the tools'
  folders first on PATH + `PYTHONUTF8`/`PYTHONIOENCODING`). Rust: the probe scripts are private, as in Java.
  The library never installs anything.
- `Fetch` — `run(Request(link, outDir, nameTag, cookies, limit), tools, listener)` → `Result(outcome, reason, files,
  title)`; `command(...)` builds the command line (public for tests); `Listener` gets progress/title/raw lines (+
  `destination`, `log` defaults). Blocking; output read on its own thread. **Cancel = interrupt the calling thread**:
  kills the tool and its children (`killAndWait`), deletes announced partials, returns CANCELLED with the interrupt
  consumed. `nameTag` adds " [tag]" before the extension (InstaTray passes null: names unchanged). The tool gets a
  temporary filtered cookie copy, deleted afterwards. `Failure` classifies failures (permanent vs retry).
  `toPlayableMp4` (gallery-dl results; the app calls it; an interrupt kills ffmpeg and deletes the partial .mp4,
  like Rust's `Cancel`). Rust's `fetch::video_height` takes a `Cancel` too; `fetch::ffprobe_for` (Java
  `Media.ffprobeFor`) = ffprobe next to ffmpeg.
  Since core-1.0.5: `PUBLISHED_PREFIX` line (`--print before_dl:PUBLISHED %(upload_date)s`) → `Listener.published`
  (default no-op); `publishedDate(Request, Tools)` (+ `publishedDateCommand`: `--skip-download --print
  %(upload_date)s`, cookies, 45 s) and `uploadDate(text)` (validates YYYYMMDD). Since core-1.0.7
  (Rust engine 1.0.7): `AUTHOR_PREFIX`, `AUTHOR_FIELDS`, `Details`, `details`, `detailsCommand`, `author(text)`, `Listener.author`,
  `Tools.YT_DLP`/`Tools.GALLERY_DL` (Rust `tools::YT_DLP`/`GALLERY_DL`: the tools' command names).
  The Rust engine has no `published_date` (the app uses `details`).
  Since core-1.0.8 (Rust engine 1.0.8): YouTube's "This video is unavailable" = `NOT_FOUND` (not retried).
- Behind `Fetch` (package-private, free to change; `Fetch`'s public methods only forward to them): `Commands` (the
  command lines), `FetchOutput` (reads the running tool: one small method per kind of line), `CookieCopy`
  (try-with-resources temp copy), `Leftovers` (partials, `isLeftover`, `lowOnSpace`), `Media` (`plannedHeight`,
  `videoHeight`, `toPlayableMp4`), `Processes.killAndWait`. Behind `Links.pageVideos`: `PageScan`.
- `Quality` — resolution cap (BEST, P2160…P360): `ytDlpFormat()` = `bv*[height<=N]+ba/b[height<=N]/bv*+ba/b` (within
  the cap, else anything; the `-S` H.264-first sort is unchanged). `Request` has a 6th component `quality` (null =
  BEST); the 5-argument constructor stays (Unichat). gallery-dl ignores it (original files).
  7th component `fragments` (added after core-1.0.3): `--concurrent-fragments N` when > 1, yt-dlp only; the 5/6-arg constructors keep 1.
 With concurrent fragments each piece is `dest.part-FragN` (`.part` while downloading): `FetchOutput.fragments` reads
  "Total fragments: N" and a cancel deletes them by exact name (they were reused by a retry at another quality →
  mixed resolutions). A retryable failure with usable space < max(512 MB, biggest file the run touched — announced
  or "already downloaded"/"[Fixup…] of") becomes `DISK_FULL` (`Leftovers.lowOnSpace`; ffmpeg's "Conversion failed!"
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
  channel's commands goes into `main.rs`. Modules (the Java classes they replaced, for older notes; those marked
  *shared* live in `back/shared`, see "Back and front"):
  - `prefs.rs` *shared* (`Prefs`; `read` = the one place keys get their defaults; the window uses this same
    `Prefs`, `replace`d from each state; every setter goes through `apply`: an unchanged value is neither saved
    nor told) + `settings.rs` (settings.properties, the `Disk` store, `Disk::in_dir`).
  - `tray/` (`TrayUi`, `Ui`: `status` takes a `Message`, re-worded on a language change; `NativeBar`,
    `MenuActions`): `mod.rs` = icon, menu, status line, badge, tooltip (sent only when it changes), notifications, the
    `Backend` trait; `mac.rs` = the Swift helper; `windows.rs` = `Shell_NotifyIconW`, menu, balloons, clipboard.
    Icons come from the `back/icon` crate. `Source` (what the tray reads of the queue: pending, site, percent, current, paused, tools busy).
    `src/testkit.rs` (`Said`, `temp_dir`; `#[cfg(test)]`) = what the back's tests share.
  - `queue.rs` (`DownloadQueue`): jobs.tsv (lines: `jobline.rs`), `Pending` + condvar worker, retries; each job gets
    its own `Cancel` when the worker takes it, `Gate::fetching` = a tool is running (an install waits only for
    that, so the worker can install a missing tool itself; a taken job waits while tools are replaced); a worker
    panic is logged and fails the row ("internal error"); submodules `queue/history.rs` (`History`: downloaded.txt), `queue/details.rs`
    (`start_details` / `details_when_idle`: published dates/authors), `queue/reasons.rs` (`reason_message`: every
    failure reason, retryable ones, missing tools and time-outs too; fake_back uses it for its sample failures);
    a retry's wait is data too (`wait_message`: "%d s" / "%d min"). `Pending::take` (cancel/remove), `Failure` (Retry / Permanent /
    PermanentSilent). Tests without the worker.
  - `intake.rs` (`LinkIntake`): clipboard watcher (`watch`; waits for `skip_what_is_copied` at start), `handle_with`
    (private; outside callers use `IntakeHost::submit` = force), pasted pages, the catch-all `Probe`, the notice.
  - `toolsetup/` (`ToolSetup`; reaches the app through `Ui` and `Gate`): `mod.rs` = the struct, `Gate`,
    `run_install` (queue held) / `run_logged`, `brew_command`, `installing` (the progress line); `locate.rs` =
    `locate`/`Located` (`for_engine`), `tool_name(Engine)`, `find_bin`, `missing_tools`, `library_python`,
    `tool_environment`, finding brew/winget/python (Windows: every `Python3*` folder, 3.10 or newer, newest
    first; winget ids, the venv rule and the pip line live here, "keep in sync with windows/install.ps1"),
    `ffmpeg_reading` (ffmpeg's command start, for audio and thumbnails);
    `install.rs` = `ensure_tools` (returns nothing: the caller looks for its tool again), `install_tools` (the Ajustes button), brew/winget/pip installs, Homebrew's .pkg;
    `upgrade.rs` = `start_maintenance` (ensure, then `upgrade_tools_if_stale`), `upgrade_steps` (runner gets
    `(Step, args)`: `brew <verb> <args>`); `pixiv.rs` =
    `connect_pixiv`.
  - `setup.rs` (`Setup`), `jobfiles.rs` (`JobFiles`), `audio.rs` (`AudioExtract`), `residues.rs` (`Residues`; the
    running download reaches it through the `RunningDownload` trait),
    `cookiefiles.rs`, `autostart.rs`, `opener.rs` (`Opener`, `playable_path`), `proc.rs`, `platform.rs`, `files.rs`
    (`write_atomically`: settings.properties, jobs.tsv, thumbnails), `thumbs.rs` (the rows' pictures), `log.rs`
    (writes nowhere until main.rs's `log::to`; tests never set it: it is process-wide), `b64.rs` *shared*, `names.rs` (+ *shared*), `query.rs` *shared*,
    `job.rs` (+ *shared*), `jobline.rs`, `hosts.rs` (the four host traits; `QueueStatus` = paused / tools busy, which `QueueHost` and the
    tray's `Source` build on; `Reply` = a one-time answer; `SetupHost::missing_tools` answers through a callback), `wire.rs`/`ops.rs`/`message.rs`
    *shared*, `channel.rs`, `backlink.rs`, `frontlink.rs`, `lang.rs` (+ *shared*), `time.rs` (+ *shared*: local
    dates/day starts, YYYYMMDD; the window's dates use it too).
  Shared helpers have one owner: `names.rs` (`shorten`, `keep_end`, `file_name`), `wire.rs` (`line`,
  `hello`/`read_hello`, every shape), `time.rs` (every date: `format_local`, `format_day`), `prefs::key` (every settings key; the tray uses them
  too; the app's `prefs::back_key` = back-only keys that are not choices) + `prefs::value` (one parser per value, for `read` and `apply`), `JobState::progress_line` (tooltip and row),
  `b64` (shared: the thumbnails on the channel, the macOS helper's protocol, PowerShell's `-EncodedCommand`), `channel::loopback`, `platform::bundle_resource` / `bundle_helper`, `tray::keep_last` (the notifications' bounded memories),
  `proc::command` / `proc::run_lines` (every child process, the menu-bar helper too; the engine's `no_window` /
  `is_executable`; `run_lines`' limit is a real one, read on its own thread) + `proc::wait_or_kill` (time-limit a
  started child: the front on quit; audio encoders go through `run_lines`' limit) + `proc::strings` (a command line from literals), `names::one_line` (tab/newline-free fields), `opener::forget_playable`, `platform` for every
  OS-specific command or path (`shell_open`, `osascript`, `notification_command`, `terminal_command`,
  `open_in_terminal`, `install_pkg_as_admin`, `curl`, `launch_agents_dir`, `reg_delete_value`, `link_count`,
  `running_under_rosetta`, `window_exes` (the front's program), `play_dir_in` / `needs_play_link`,
  `SHARED_HOME_FOLDERS`, `APP_NAME`, `BREW_BIN_DIRS` (= `src/common.sh` `find_brew`), `powershell`,
  `winget_alias`, the Windows file names `BACK_EXE` / `WINDOW_EXE` / `ICON_FILE` / `STARTUP_LNK` (= windows/common.ps1)), `toolsetup::{YT_DLP, GALLERY_DL,
  FFMPEG, DENO}` (the first two re-exported from the engine's `tools`), `job::keeps_originals` (*shared*: gallery-dl sites; also leaves them out of Ajustes → Calidad), `fetch::ffprobe_for`, `hosts::answer` (work on a thread, then answer),
  `QueueHost::find_key` / `find_id` (rows by key / by the channel's id), `CookieFiles::probe_request`, `Job::first_file`; enums that cross the channel are
  `channel_enum!`s (`VALUES` + `name` + `parse`; ops and events too: `ops::Op`/`Event`; a new op goes into PROTOCOL.md's table or `ops.rs`'s
  test fails); every wire shape is `x` + `read_x` with a round-trip test. The window's rows are the shared `Row`
  (wraps `JobState`, Deref); its previews build `Row`s and run the shared `query.rs`/`wire.rs` on them.
- The window never opens files itself: open/reveal/openFolder/output/copy are requests to the back (PROTOCOL.md);
  the back's four host traits (`hosts.rs`) are split by who asks (queue + intake = downloads window, actions + queue
  = Acciones, setup + prefs = Ajustes); `ActionsHost` = questions about a row's file, so the downloads window's
  `thumbnail` is there too.
- Widgets (`back/window/ui/widgets.slint`): `PillButton` (text+icon, ellipsized), `IconButton`, `Switch`, `Chip`,
  `Choice` (pill menu, opens a `MenuList`), `Field` (placeholder), `ProgressBar` (shimmer/sweep), `GlassScroll`;
  `glyph.slint` (the drawn icons), `rows.slint` (the list: one painted row per job, its mouse/context menu),
  `notice.slint` (NoticeBanner), `confirm.slint` (`Sheet` → ConfirmSheet, Sí/No by default, and LinkSheet), `form.slint` (cards/option rows,
  `OptionSwitch`/`OptionChoice`/`OptionButton` = a row whose control is named by its own title/help, `Form.control-w`,
  `Form.wide-control-w` for Calidad's per-site menus (OptionChoice's `control-w`); an Option's `title-mark` draws ✓
  after its title). Keys: Esc + ⌘W close Ajustes/Acciones (⌘W on an open sheet
  answers No, then closes); ⌘, opens Ajustes; Delete/Backspace = the row's dismiss action (confirm).
- `job.rs` (app's `Job` over the shared `JobState`; jobs.tsv lines in the app's `jobline.rs`) — one download: `id` (session-unique, how the channel names rows), status
  (QUEUED/DOWNLOADING/DONE/FAILED/CANCELLED), percent, retry attempt, `notBefore`, title, `published`, `author`, yt-dlp
  output (session only), announced destinations; persisted as TSV (12 columns: 9th title, 10th published
  `YYYYMMDD`/""/"-", 11th author/""/"-", 12th `downloaded` = epoch ms it finished (DONE only; "" = unknown, older rows); 6th message = the Spanish text when it has no args and doesn't start with
  `{`, else the `Message` JSON; older 7–10-column and plain-text-message lines still load). `bytes` (file size) is computed at load/after download, not saved.
- Publication date and author (user asked): `Fetch` prints them before downloading (`PUBLISHED`, `AUTHOR` =
  `Fetch.AUTHOR_FIELDS` `%(uploader,channel,creator,uploader_id)s`) → `Listener.published/author`; older DONE rows
  missing either get both from `queue.rs` `start_details` (`Fetch.details`: one line "date TAB author"), one at a
  time, only while idle, 3 s apart, on a thread that ends when nothing is left or the queue gets busy and is
  started again when the queue goes idle (`details_when_idle`: no idle wakeups); no answer = retried next start (could be the network), what the site answered
  without = "-", gallery-dl sites = "-" (no cheap way to ask). Shown in the row ("publicado 20/12/2026 por X"),
  used by the published sorts and the author menu/search.
- Search and order (user asked: "un filtro complejo que en el front se debe poder ver sencillo"): `query.rs` (words
  → sites (OR) / @author / hoy·ayer·semana·mes·año / borrados / -word / "phrase"; `Sort` NEWEST…SIZE, unfinished
  rows stay on top; NEWEST/OLDEST = "Descargadas hace poco/más", by `Row::downloaded_at` (`downloaded`, else `created`; user asked
  2026-12-29 for the download date), which hoy/ayer/semana… go by too; setting `sort`) runs in the back (`query.rs`, tested; the window's previews use it too). Site and author menus next to the sort (user asked: "filtros por source, por
  autor"; session only): `query::Menus`, options + counts come back as `filtered.sites/authors` (each counted with
  the other menu, ≤ 50 authors). Window minimum width 660 for the box + three menus. The window's chip, search box, menus and sort `Choice`
  (`query::Request`) go as `filter` with every `state` and come back as `filtered`. Bulk footer
  actions only touch the shown rows.
- Thumbnails (user asked 2026-12-27: "los thumbnails del sistema … sin que coma mucha ram … con la ventana cerrada
  igual que ahora"; then "ambas" = both looks, a choice): `thumbnail` op → `ActionsHost::thumbnail` →
  `thumbs.rs` (`Thumbs`: macOS Quick Look `qlmanage -t` (`platform::quick_look_command`), else/Windows ffmpeg's
  `thumbnail` filter; 10 s limit (qlmanage hangs forever on a broken mp4), one at a time, cut by
  `instatray_icon::cover_png` to `replies::THUMB_W`×`THUMB_H` (128×72), cached as files in `<state>/thumbs/` keyed by
  path+size+mtime, an empty file = none, ≤ 400 kept). The back keeps none in memory. The window asks one at a time,
  only while visible, only for shown rows with `view::file_there` (DONE, file there), keeps only those
  (`State::pictures`), drops them all on hide. Ajustes → Apariencia → Miniaturas (`thumbnails` = `prefs::Thumbnails`
  off/on/both, default on; Slint enum `Pictures`): on = picture with a 16 px site tile on its corner (the tile alone
  where there is none), both = tile then picture, off = tile only. Rows' text start: `Grid.row-text-x(pictures)`.
- Downloads window (`downloads.rs` + `downloads.slint`) — the only window (empty list with nothing filtered out:
  `view::empty_text(filter, watching)` + a tinted "Pegar enlace" = the link sheet; empty because of a chip, the
  search or a menu: "Limpiar filtros" (`clear-filters` → chip Todas, search and menus cleared, order kept; user asked
  2026-12-29); a failure whose message is
  `job::COOKIES_NEEDED` (`view.rs` `needs_cookies`) gets `Action::COOKIES` "Ver cookies" as its blue button =
  Ajustes on `SettingsTab::Cookies` (`Hooks::settings(Option<SettingsTab>)`; the Slint enum `SettingsTab`, its tabs a
  `tab-names` list); the row menu adds Abrir página when no
  button has it; a row whose title or grey line is cut shows both whole in a tooltip; the search `Field` shows a
  magnifier `glyph`; Ajustes' section headers are sentence case, bold, text colour; its Cookies card has "Ver
  sitios" → the Cookies tab): a frosted bar on top (filter chips, then
  Descargar + an icon-only ⚙ Ajustes on their right; the notice; search and menus; user asked 2026-12-27 for the
  filters to weigh more and the link field to go), one painted row
  per job (buttons in a fixed column, `Grid` global), contextual footer, collapsible "Detalles" (yt-dlp output, `output`
  op); polls every 500 ms while visible; selection by row id (`selection.rs`).
- Ajustes (`settings.rs` + `settings_view.rs` + `settings.slint`; ⌘,) — tabs General / Calidad / Cookies; each page
  scrolls (`GlassScroll`) and the window is sized to its content capped at the screen height (`placement.rs`; user
  asked for scroll when needed). Calidad (user asked): general cap (setting `quality`) + one menu per yt-dlp site
  (`quality.<SITE>`, absent = "Predeterminada (…)"). System Settings layout: a rounded card per section (Apariencia,
  Carpeta, Descargas, Inicio, Avisos, Cookies, Mantenimiento, Requisitos, Acerca de), one option row each (title +
  grey help left, control right: `Switch`, `Choice` pill menu, `PillButton`; menus and "Cambiar…" share
  `Form.control-w`, Calidad's per-site menus `Form.wide-control-w`). Folder, clipboard, embeds, retries, notifications, cookie status, "Instalar o actualizar"
  (`installTools`: brew install missing + brew upgrade the four tools; no lock — the back's install waits for the
  running download, which may call ensure_tools). No Homebrew → the button installs it too (user request): latest
  release's `Homebrew.pkg` (github.com only) via `osascript … installer -pkg … with administrator privileges`
  (native password dialog); setup.command in Terminal only if that fails. Last card "Acerca de" = `AboutSlint`
  (license; see "Back and front").
- What went wrong and what to do (user asked, 2026-12-28, after a YouTube "pide sesión" they couldn't read):
  `view::problem` (`Problem`: reason whole, `help` = what to do, `fix` = `Fix::Cookies`/`Tools`/`Retry`, `urgent` =
  only the user can fix it: the shared `job` templates `COOKIES_NEEDED`, `TOOL_MISSING`, `YOUTUBE_PART_MISSING`,
  `DISK_FULL`, `PIXIV_CONNECT`, which the back's reasons.rs uses) for FAILED rows and gone files; the row's tip
  shows it (`RowData.help`), Acciones opens with a "Problema" card (its `on_settings` hook), Ajustes → Cookies says
  how to export cookies. Then (user: "una zona para mostrar esos mensajes muy importantes"): the alert over the
  list (`notice.slint` `AlertCard`, `view::alert`): the newest urgent problem among all failed rows (not only the
  shown ones), once for every row with the same message ("(%d descargas)"), its button = the `Fix` (Retry retries
  them all); ✕ hides it for those rows this session (`State.dismissed`), a new failure brings it back. A `COOKIES_NEEDED`
  failure's steps (`COOKIES_HOW`) reuse that message's arguments (site, what the file name must say).
- Acciones (`actions.rs` + `actions_view.rs` + `actions.slint`) — "Acciones" of one row (⋯ column, left of ✕/🗑;
  also the context menu), user asked for it: watch/reveal, copy the link ("Copiado" after), file still at its path, quality of the file
  (`Fetch.videoHeight`: ffprobe next to ffmpeg) vs Ajustes vs today (`Fetch.plannedHeight`: same -f/-S with `--print
  %(height)s`, no download; `inspect` op) → "Borrar y volver a bajar" only when the inspection's `can_redownload`
  (file exists AND differs; tested), confirm, `redownload` deletes `job.files` and enqueues. Uses form.slint's
  cards/rows like Ajustes. "Borrar archivo" (also context menu; user asked): `deleteFiles` deletes for good (no
  Trash), keeps the row (→ `missing`), and removes the `.InstaTray-play` hard link (else no space is freed);
  redownload does the same. Confirm with No by default (ConfirmSheet `yes-default: false`).
- Acciones → Sonido → "Extraer" (user asked: "the sound with the same quality it was
  downloaded with, using different encoders but always the one that compresses best"). Read as: never lose
  quality, smallest file that keeps it. Lossy sound (AAC/Opus/MP3: nearly always) = stream copy into its own
  format (`.m4a`, `.opus`, `.mp3`, else `.mka`); lossless sound (PCM/FLAC/ALAC…) = every lossless ffmpeg encoder
  competes (FLAC -12, ALAC, TTA, WavPack; float PCM only WavPack) and the smallest stays. Never add a lossy
  encoder here. Next to the video, never overwrites (ALREADY_THERE; second click reveals it); temp files
  `<video>.soundN.temp.<ext>`. `extractAudio` op; the work is `back/app/src/audio.rs` (tests there).
- A DONE row whose file is gone (`missing`, not persisted; `checkFiles` op on show and every 3 s while the window
  shows, and at load) looks like a failure: red "El video ya no está en la carpeta", Abrir página + Reintentar
  (user asked).
- Ajustes → Mantenimiento → "Limpiar residuos" (user asked): `findResidue` → confirm (No default) →
  `deleteResidue`. Residue = `Fetch.isLeftover` names (.part/.ytdl/.part-FragN(.part)/.temp.ext; never .fNNN
  intermediates) in videosDir (depth 2), `Fetch.isCookieCopy` in the temp dir (older than the running fetch,
  `fetchStartedAt`), everything in `.InstaTray-play`. While downloading: skips the running job's destinations and
  files modified < 10 min ago. Space counts 0 for hard links whose video remains. If TCC refuses listing the videos
  folder, `folderUnreadable` says so. Tests clean their temp dirs (`Check.tempDir`).
- Ajustes → Cookies: each row also has a switch to turn the site off (user asked; with or without cookies): setting
  `site.<SITE>=off`, `prefs.rs` `site_on`; `intake.rs` `handle` skips their links unless `force` (window field, "Descargar enlace
  copiado ahora", control `get`), and the startup notice leaves them out. Named sites only (catch-alls keep their
  own switches).
- Tray menu (user trimmed it): status line, Vigilar portapapeles, Avisar si falla, Descargar enlace copiado ahora,
  Mostrar ventana / Abrir carpeta, Cerrar interfaz, Ver registro / Salir del todo (lines found by their label key,
  never by position). No cookies line, no duplicates of Ajustes or window controls; the idle status is "Listo —
  copia un enlace de video" ("Listo — pega un enlace en la ventana" with the watcher off; not "Vigilando
  portapapeles", which repeated the switch under it).
- `view.rs` — pure presentation rules (filters, row actions, grey status line, footer, empty texts); tested.
- `theme.rs` — light/dark palettes into each window's `Theme` global; Ajustes "Tema" (Sistema/Claro/Oscuro, setting
  `appearance`, user asked for it); with Sistema the window follows the system by itself (winit tells Slint). Every
  shade whose contrast matters (chip-off, field, field rim, selection, focus, track, bar) is a palette colour read by
  theme.slint, so the WCAG test checks what is painted.
- Liquid Glass skin (macOS 26 style; user asked for "ultra modern", replacing the earlier WMP11/Vista skin):
  `theme.slint` (`Glass`: frosted bars, pill controls, system accent blue, soft top light + specular rim);
  `glass.rs` = the shimmer / sweep phase clock (tested) fed to the `Anim` global; widgets.slint turns it into positions.
  The 40 ms animation timer runs only while a download row is shown; hidden window = no timers at all. Keep idle
  CPU near zero.
- `test.sh` — `cargo test --workspace` (engine, shared, back, icon, window), builds `fake_back`, then the Java side: the
  `core/` library's plain-main tests (`core/test/`, no JUnit; `JavaParity.java` compiled with them) the java parity
  step (see "Engine in two languages"). The translation check is a Rust test (`back/shared/src/lang_check.rs`). Run `./test.sh` before committing. Java needs a JDK 21 (developer only). On Windows
  (Git Bash, `JAVA_HOME=<a JDK 21>`) what needs macOS/Linux prints `SKIP …` (FetchTest's fake tools: shell scripts,
  `Check.POSIX`; the shebang reader); the Rust tests' fake tools are `#[cfg(unix)]`. Expected paths are built with
  `Paths.get(…)` / `Path::join`, never written with "/".
- `back/icon` (`instatray-icon`) — procedural Liquid Glass squircle icons (first ported from the deleted `AeroIcon.java`, same
  pixels within antialiasing); one `Palette` per `Site` with the same enum name (`Palette::for_site`; kept out of the
  engine). Its bin: `instatray-icon iconset DIR` (PNG set for iconutil) / `ico FILE` (Windows icon), used by build.sh, and
  `sheet DIR` (the README's icon-states/icon-palettes images). API: `render(size, palette, Mark, progress:
  Option<f32>)` → PNG (`Mark::Arrow` / `Badge("45%")` / `Bare` = the window's site tiles, no font read),
  `render_rgba` (same, raw straight RGBA: the window's tiles), `render_idle`, `render_tray_arrow`, `decode_rgba`
  (Windows' tray: it gets the PNG through `Backend::set_icon`), `cover_png` (the thumbnails' cut). tiny-skia 0.12 = the version Slint builds.
  Badge digits: the system's bold font read with `skrifa` 0.44 (the version Slint builds; HarfBuzz contour style, as
  ttf-parser drew them: the renders stayed byte-identical when it replaced ttf-parser, 2026-12-27).
- `src/InstaTrayBar.swift` (→ `Contents/Helpers/InstaTrayBar.app` since 2.2.0: an app of its own, bundle id
  `local.instatray.helper`, named InstaTray with its icon, LSUIElement; built by `swiftc` in build.sh, which writes its
  Info.plist and signs it; driven by
  `back/app/src/tray/mac.rs`): the menu-bar item drawn natively (user wanted the least margin: a Java TrayIcon was
  45pt wide; native variable-length item around the 22pt icon = 38pt, the 8pt each side is macOS's own item spacing).
  Line protocol on stdin (`icon` base64 PNG, `tip`, `menu` snapshot, `open` = click it, for capturing the highlight,
  `read` → `clipboard<TAB>b64 text<TAB>b64 html`, `copy <b64>`, `notify <tag> <b64 title> <b64 text>` → `notified <tag>` on a click / `unnotified <tag>`; a menu line's `checked -1|0|1`: -1 = not a switch,
  drawn like 0) / stdout (`click <index>`, `clip`). Its exit goes through `RunLoop.main.perform` (works with the
  menu open). Must stay
  variable-length: a fixed length drew the click highlight off-centre (user noticed). Restarted if it dies.
  Icon size unchanged (user: "el icono que se mantenga como estaba").
- `back/app/src/autostart.rs` — Ajustes → Inicio → "Abrir al iniciar sesión" (user asked for it, also to find and remove
  the login entry of another copy). Windows: `Startup\InstaTray.lnk` (same as install.ps1) + scan of the Startup
  folder and HKCU `Run` for anything opening InstaTray.exe or an older copy's InstaTray.jar, via PowerShell
  `-EncodedCommand` (no quoting issues). macOS: `~/Library/LaunchAgents/local.instatray.plist` (`open InstaTray.app`); login
  items added by hand need Automation permission to read, so they are ignored. The switch is on for ON and OTHER
  (another copy); a click on OTHER repoints to the running copy. Never rewritten automatically (a dev build would
  steal it). The macOS half is untested on a real Mac (written on Windows, 2026-12-04).
- `back/app/src/platform.rs` — everything macOS/Windows-specific for the back, pure and tested with the OS as an
  argument: state dir, tool lookup dirs + exe names, PATH for tools, Windows dark mode,
  reveal/open/console commands, PowerShell, winget's alias.
- `windows/` — sources of the Windows package: `header.cmd` + `install.ps1` / `uninstall.ps1` (UTF-8, no BOM).
  build.sh glues header + `common.ps1` (`Lang-English`/`Msg`, `Say`, `$app`, the file names `$backExe`/`$windowExe`/`$iconFile`/`$uninstaller`, written once: build.sh reads them from there
  (`ps1_name`), `platform.rs` repeats them as consts, the two shortcut paths, `Wait-Enter`, `Stop-InstaTray`) + script into one `.cmd` each (user asked: no .ps1 in the zip, nobody knows how to open
  them): the header runs the rest of its own file as PowerShell, read as UTF-8; `$env:INSTATRAY_CMD` = the .cmd.
  Zip layout: only `Install InstaTray.cmd` at the top (obvious what to click; it says to unzip first when run from
  inside the zip), `files/` = `InstaTray.exe` (the back) + `InstaTrayWindow.exe` (the front, cargo's
  `instatray-window.exe` renamed), both cross-built with `x86_64-pc-windows-gnu` + Homebrew mingw-w64,
  `InstaTray.ico` (`instatray-icon ico`), `Uninstall InstaTray.cmd` (install.ps1 copies it next to the app too; opened from there it goes on from a copy in %TEMP%, since it deletes that folder). No Java: install.ps1 no longer installs it, and
  removes an older version's `InstaTray.jar`/`java.txt` (and stops its javaw; these Java cleanups, and
  frontlink's `instatray-front.jsa`, can go once no Java version is left to update); shortcuts start the back's exe. File names and script comments in English (user asked); the messages follow the app's language. The scripts are never run as
  .ps1 files. `Lang-English` takes the whole `language=` value (en / es, else the system's), like common.sh. install.ps1 wants
  Python 3.10 or newer, and checks every program it runs (`Check-Native`: winget, venv, pip; winget's "already installed" codes pass). Result: `dist/InstaTray-Windows.zip` (git-ignored). Parse-check: `pwsh` is installed via Homebrew.
- `src/launcher.sh` → `Contents/MacOS/InstaTray`: only checks for Homebrew, then starts `instatray-back` detached;
  the back installs missing tools itself (`toolsetup` `ensure_tools`, at start and when one disappears). No
  Homebrew → dialog (texts passed to AppleScript as `on run argv` arguments, never pasted into its source) +
  `setup.command` in Terminal (official installer needs the admin password). Test hook: `INSTATRAY_FAKE_NO_BREW=1`.
- `src/setup.command` → `Contents/Resources/`: installs Homebrew, reopens the app (whose back installs the tools).
- `src/common.sh` → `Contents/Resources/common.sh`, sourced by launcher.sh and setup.command (only sourced: no `#!`):
  `STATE`, `lang_english`/`msg`, `find_brew` (its two prefixes = `platform.rs` `BREW_BIN_DIRS`).
- State in `~/Library/Application Support/InstaTray/`: `settings.properties`, `jobs.tsv` (last 200, unfinished jobs
  resume on start), `downloaded.txt`, `instatray.log`, `front.log`. (The filtered cookie copy is a temp file Fetch deletes after each download.)

## Build / run
- `./build.sh` — no JDK: `cargo build --release` of `instatray`, `instatray-window`, `instatray-icon` (→
  `Contents/MacOS/{InstaTray (= launcher.sh), instatray-back, instatray-window}`, `Contents/Resources/{InstaTray.icns,
  setup.command, common.sh}`, `Contents/Helpers/InstaTrayBar.app`; no jar), icons by `back/target/release/instatray-icon iconset DIR` (+ iconutil) /
  `ico FILE`; bundle version read from `back/Cargo.toml` (only inside `[workspace.package]`, else the build fails; shared by app, shared and
  window: Acerca de shows it; engine and icon keep their own). Signs `InstaTray.app` (below), copies it to
  `~/Applications/InstaTray.app` and symlinks `~/Documents/InstaTray.app` there; last, cross-builds both Windows exes
  and the zip (`SKIP Windows zip` without the `x86_64-pc-windows-gnu` target or mingw: the earlier `dist/` stays).
  **Never run the app from the repo** (it is inside ~/Documents): macOS silently refuses such an app every hard link
  touching ~/Documents (EPERM, no prompt; writes still work), which broke "Ver" (2026-12-26; the identical bundle
  outside Documents works). Diagnose with control `playable FILE`.
- Signing (user approved, 2026-12-26): build.sh signs `instatray-back`, `instatray-window`, the helper's
  `InstaTrayBar.app`, then the bundle (no
  `--deep`) with the self-signed "InstaTray Local Signing" identity in the
  login keychain (code signing only, 10 years, key usable by /usr/bin/codesign only; untrusted is fine for codesign),
  so macOS keeps the Downloads/Documents permissions across builds (designated requirement = identifier +
  certificate leaf). Without it, ad-hoc: every build is a new app and TCC asks again, blocking the thread that
  touched the folder until answered. To recreate: `openssl req -x509` with EKU codeSigning → pkcs12 →
  `security import … -T /usr/bin/codesign`.
- Quit the running copy first: `pkill -f instatray-back` (only when control `queue` answers exactly `running`).
- Rust: rustup's toolchain (`export PATH="/opt/homebrew/opt/rustup/bin:$PATH"`; build.sh/test.sh find it through
  `back/cargo-env.sh`), workspace `back/` = `engine`, `shared`, `app`, `icon`, `window`; dependencies used by several
  crates are declared once in `[workspace.dependencies]`, our own crates too (`x.workspace = true`); both scripts say
  plain `cargo` (cargo-env.sh puts it on PATH). test.sh runs fmt, clippy (both targets), the tests
  and coverage (see "Code health"). `[profile.dev]` = `debug =
  "line-tables-only"`, dependencies without debug info (full debug info filled the disk once: 7 GB).
- Java (JDK 21, Homebrew openjdk) is only for developing `core/` and running test.sh's Java part; the app needs none.

## gallery-dl specifics
- Run with `-o output.mode=terminal -o output.shorten=false -o downloader.progress=0`: pipe mode prints no progress
  and terminal mode would truncate paths to 80 columns. Output is read with `FetchOutput.readSegment` (splits on `\r` and `\n`).
  Lines: `  /path` = file starting (→ destinations + tooltip name), ` 45%  1.2MB 300kB/s` = progress,
  `✔ /path` / `* /path` = saved, `# /path` = already there.
- `--filter` keeps only video/animation extensions (zip = Pixiv ugoira, `--ugoira mp4`); non-mp4 results go through
  `Fetch.toPlayableMp4()` (ffmpeg → H.264/AAC). Filename `{category}_{id}{num:?_//}.{extension}`.
- Pixiv needs `gallery-dl oauth:pixiv` once (token cached by gallery-dl); no menu item (user removed it): the first Pixiv
  download failing for lack of a token opens Terminal (`toolsetup/pixiv.rs` `connect_pixiv`, once per session).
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
  downloads): URLs whose first suitable yt-dlp extractor is Generic (probe prints `*`, kept in `generic_urls`, checked
  after gallery-dl). Key `embed:<host>:<url hash>`. Prints `FOUND …` into Detalles, kept raw; the window words it (`words::found`).
  No-video/404 results fail silently (no notification). No site-specific workarounds; never tailor it to piracy
  sites.
- Pasted HTML (`Links.looksLikeHtml`: page source in the plain text, or the `allHtmlFlavor` of a rich copy via
  the HTML flavour the tray's `Backend::read` returns): `Links.pageVideos()` → media (video/source, og:video, JSON-LD contentUrl, .mp4/.m3u8/.mpd URLs,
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
- Window Descargar (`submitCopied` op = `IntakeHost::submit_copied`: what is on the clipboard; found nothing → the
  window's link sheet, `confirm.slint` `LinkSheet`, ⌘L opens it directly, its text goes as `submit`; the sheet stays,
  "Buscando el video…", until the answer), control channel `get TEXT` (`IntakeHost::submit`) and tray "Descargar
  enlace copiado ahora" (`submit_copied`) call `intake.rs` `handle_with(text, html, force=true)`: re-download allowed and EMBED allowed even
  with `embeds` off (`links_in(text, embeds || force)`).

## Windows
- Windows support added 2026-10-26; keep the logic in `platform.rs` with unit tests (OS as an argument).
- **Tried on a real Windows 11, 2026-12-28** (2.0.0, 2560×1440, taskbar at the bottom, system language English):
  installer over the Java version and from scratch, uninstaller, tray icon + menu, second launch, every op of the
  channel against real downloads (YouTube: download, cancel, retry, re-download, delete file, sound, thumbnail,
  inspect, residue), clipboard watcher, login entry on/off, the three windows through UI Automation (chips, search,
  menus, tabs, Acciones), Spanish + light, the hidden front. Idle: back 14 MB working set (4.5 MB private), window
  30 MB more. `cargo test --workspace`, fmt and clippy also pass natively (host `x86_64-pc-windows-gnu`; needs
  binutils' `dlltool` + `as` on PATH, e.g. from WinLibs). Not tried there: gallery-dl sites, catch-all/embeds,
  Pixiv's console, the cookie-file picker, "Instalar o actualizar" with something missing, the balloon seen on
  screen, keyboard-only use, several monitors / other scales. What it found (keep it so):
  - **A cloned socket keeps its own read timeout on Windows**: clearing it on one half left the reading half with
    the 2 s first-line limit, so a front silent that long (a picker open, the window hidden with `frontAtStart`)
    lost its connection and ended. Set/clear time limits on the half that reads (`channel.rs` `connection`,
    `remote.rs` `connect`; test `the_front_may_stay_silent_longer_than_the_first_line_may_take`).
  - **Explorer's `/select,"path"` can't be an argument of `Command`** (Rust quotes all of it and escapes the quotes:
    Explorer opened Documents). `platform::reveal` = `ShellExecuteW("explorer.exe", explorer_select(file))`.
  - **`WScript.Shell.CreateShortcut` opens a shortcut that exists**: set every field, `Arguments = ''` too
    (install.ps1 `Make-Shortcut`, `autostart.rs`): the Java version's `-jar …InstaTray.jar` stayed and Ajustes
    said the login entry opened another copy. `autostart::target` reads `…InstaTray.exe <anything>` as that exe.
  - **winit gives no work area**: Ajustes went under the taskbar. `placement.rs` asks `GetMonitorInfoW` on
    Windows (`room_of_work_area`: usable area minus the window's own title bar and borders); macOS keeps the
    fixed margin (`room_of_screen`).
  - Paths a tool announces may mix `/` and `\`: compare them normalized (`residues.rs` `Context::new`).
  - A Windows checkout has CR-LF files (`core.autocrlf`): tests that read a repo file split on `\n` only after
    folding CR-LF (`ops.rs`); `cargo fmt --check` there reports "Incorrect newline style" for every file (noise).
- Tools: Python/ffmpeg/deno via winget (no Java since the Rust window); yt-dlp + gallery-dl in the app's venv
  `%LOCALAPPDATA%\InstaTray\tools` (pip), because the catch-all probes import their Python packages — the standalone
  .exe builds can't run them. `library_python` = the venv's python.exe on Windows. Never use the python.exe under
  WindowsApps (Store alias); `find_winget` checks that alias explicitly (file checks may not see it).
- Tool processes get `PYTHONUTF8=1` (gallery-dl's "✔" and non-Latin titles), PATH joined with ";".
- Notification-area icon = `back/app/src/tray/windows.rs` (`Shell_NotifyIconW` on a hidden window, message loop on
  the main thread, `TrackPopupMenu`, balloon notifications, clipboard sequence number checked each second;
  double-click opens the window); pickers = `rfd` (native dialogs on both systems).
- `REVEAL` label "Mostrar en carpeta" ("Mostrar en el Explorador" was cut off in the button column).

## Adding a site
1. `Site` entry in `core/` (engine, label, yt-dlp filename template, cookie-file keys — keys with a dot must start the file name —,
   cookie domains). Only creator-owned platforms or video sites; never re-upload aggregators.
2. `Palette` entry in `back/icon` with the same name + `Palette::for_site` (glass colors only, no logos); its test
   `palettes_look_different` must pass.
3. `rule(...)` lines in `Links.RULES`: match only single video/post URLs (never profiles/channels/live), key = prefix:id,
   url = clean canonical URL. Add positive and must-ignore samples to `core/test/…/LinksTest` and run it.
4. Check yt-dlp has an extractor (`yt-dlp --list-extractors`) and try a real public URL with `--simulate`.

## User preferences (product decisions)
- **As silent as possible**: starts with no window (tray only); transient failures are silent; final failures notify
  (toggle "Avisar si una descarga falla"; a click shows the window). A finished download notifies too (user asked,
  2026-12-29: "si le das click, se abre en el reproductor como … Ver"; setting `notifyDone`, Ajustes → Avisos, default
  on; every DONE, "Ya estaba en la carpeta" too: user, "cuando sea"): `Ui::notify_done(title, text, file)` → the tray keeps tag → `Click`
  (`Play(file)` / `Window`, last 20) → `Backend::notify(title, text, tag)`; a click comes back as `Events::notified(tag)`
  and plays the first file through `opener::open` (= Ver), or shows the window if it is gone. macOS: the Swift
  helper posts it with UserNotifications (`notify` line → `notified`/`unnotified <tag> <why>`, logged; refused or
  outside a bundle → `osascript`, which shows as Script Editor, no click). Found 2026-12-29: UserNotifications
  answers "not allowed" without asking to any program that is not its bundle's main executable (in
  Contents/MacOS, even signed with the app's identifier), hence the helper's own app; it asks for permission at
  start (an unanswered question, asked by a short-lived program, counted as "no"; the id changed from
  `local.instatray.bar` to start clean). Windows: the
  balloon's `NIN_BALLOONUSERCLICK` (one balloon at a time: its tag). The user confirmed the click works on a second Windows PC (2026-12-30); on macOS only the test notice was seen; transient failures are retried silently (configurable 0–5 times, `prefs::RETRIES_CAP`, delay
  10s/30s/1m/5m growing linearly). Permanent failures (live, no video, login/cookies, no yt-dlp) are not retried.
- The window opens only on explicit request: tray menu, or a second launch of the app.
- Links the watcher skips stay silent but not invisible: the notice is a card under the filter chips
  (`notice.slint`, texts in `view.rs`: site tile, bold headline, grey detail = site · earlier download's title, else id; plain
  pill action + quiet ✕; the old bare text line with a blue link looked ugly, user said) (in history → "Bajar de nuevo"; on the clipboard at startup → "Descargar"), until answered or another link arrives. Nothing is ever overwritten: a re-download with the files present ends as "Ya estaba en la carpeta" (`job.rs` `ALREADY_THERE`, no announced destination). A new download of a link replaces its finished rows.
- One window only (user chose it): rows with text+icon buttons of equal width in a fixed column, filter chips,
  every row fills the same grid (user asked for it to "feel complete"), left to right: icon-only ⋯ (Acciones), icon-only `dismiss`
  (✕ cancel/remove, 🗑 delete; tooltip names it), blue `primary` (none while downloading; `PillButton` `tinted` =
  accent text on a soft accent glass, solid only on the selected row, since Enter presses it: one solid blue per
  window, Descargar; palette `tint`/`tint_hover`/`tint_text`, WCAG-tested; user asked 2026-12-27 for better
  usability keeping the look), plain `secondary` flush
  with the window edge (user moved the icon column left for that). Also:
  "borrar todas" as discreet footer text that depends on the filter (a red standalone button was rejected).
  🗑 on a finished row (user asked, 2026-12-26): first click = "Borrar archivo" (`DELETE_FILE`, confirm, No by
  default; the row stays as gone), next click = "Borrar de la lista" (`DELETE`, confirm, Yes by default); the Delete
  key also confirms. Footer "Borrar/Quitar todas" never delete files. Follows system light/dark mode unless Ajustes → Tema fixes one.
- Tray tooltip: live "Site · title — 45% · 2.1 MB/s · quedan 0:12 · +N en cola" (`tooltip()`, throttled
  `refresh_tooltip`); yt-dlp gives title/speed/eta via `--print before_dl:TITLE …` (+ `--no-simulate`) and the
  progress template; back to "sin descargas" when idle.
- Tray badge: **1 pending → download percent with a small superscript "%"** (badge text "45%"; `instatray_icon::render`'s badge keeps the
  digits full size); **≥2 pending → pending count, no "%"** (`9+` cap). The "%" is what tells the two apart. The fill level always shows the
  current download's progress (washed-out tile filling with saturated color bottom→top, meniscus line).
- Idle in the menu bar = only the download arrow (`render_tray_arrow`, user asked: "como el standard"), sent as a template image so macOS tints it (chosen in one place, `idle_icon`); Windows shows the aqua tile instead, since a fixed white arrow vanishes on a light taskbar. macOS without the InstaTrayBar helper has no item at all.
- Every other icon variant is a Liquid Glass squircle tile (superellipse, top-left light, rim one even white all around — user asked). Idle = aqua tile +
  white download arrow (also the .app
  icon). Busy = active site's palette. Instagram (multicolor, yellow-orange bottom → violet-blue top) and YouTube
  (flat single-tone red) must stay clearly distinct at 22pt. Site colors only, never logos.

## Window UI rules (popups, keyboard, accessibility; user asked, 2026-12-26)
"los textos en los popups están mal hechos", then "agrega a11y standards y manejo con teclado … tan accesible como
sea posible sin comprometer la ram". Keep all of this when adding UI:
- Popups: the `PopupWindow`'s width/height come from its content (content at x/y 0), else Slint centres an empty
  popup off its button. Menus as wide as the longest entry (cap 320 px, "…"), 24 px rows, check column, long lists
  scroll. Slint 1.19/winit draws popups inside the window and pushes them back inside its edges.
- Tooltips: always `HoverTip { tip: …; }` (widgets.slint: fills the element it is put in, nothing when the tip is
  ""; inside, our `Tip`: themed, wraps at 300 px), never Slint's text tooltip (ignores Tema, never wraps). `Tip`
  must not set x/y (left out of the tooltip's size).
- Yes/no sheets: `Question { headline, subject, detail }` (bold question, the file/title wrapping at any character,
  grey consequence), card ≤ 440 px and ≤ window − 48; Enter = blue (default) button, Esc = No, Tab between the two.
  No by default for file deletes.
- Keyboard: every control is a Tab stop with `focus-on-click: false`, Space/Enter, a `Ring` while focused (only
  when Tab brought it; never animates; it fills its control and reaches `grow` / `left`… out of it, so a control
  sets no geometry for it; the field and the list use it too, `thickness: 2px`) and the `FocusTrack` update (scrolls Ajustes to it). Groups (chips, Ajustes
  tabs, the list) are one Tab stop with arrows. Shortcuts: ⌘1–5 chips, ⌘F search, ⌘L link sheet, ⌘, Ajustes, ⌘W
  close, ⌘A select all, ↑↓/Shift/Home/End in the list, Enter = blue button, ⌫/Delete = trash (asks), Menu key /
  Shift-F10 / ⌘Enter = row menu; Ajustes ⌘1–3 / Ctrl-Tab / ←→. The window takes keyboard focus on show but puts no
  text cursor anywhere (idle cost; the link sheet's field gets one only while the sheet shows). Selection logic tested in `selection.rs`.
- Screen readers: Slint `accessibility` (AccessKit; tree built only when a reader connects: +0.2 MB measured).
  Every interactive widget sets `accessible-role/label/description/checked/value` + default action; icon-only
  buttons are named by their tip; labels go through @tr/lang.
- Contrast WCAG AA (text 4.5:1, controls 3:1, light and dark): `theme::tests::wcag_aa_contrast` — new colours must
  pass it (accent fills #0071E3 / #0A6FE0 for that). Targets ≥ 24 px. State never by colour alone. Reduce motion
  (macOS setting / Windows animations off) read once per show → no shimmer/sweep timer.
- Previews (`--preview DIR`, `INSTATRAY_PREVIEW_ONLY=part`) also open popups and press keys: check popups there.

## Code health (user asked, 2026-12-26: linters, formatters, pedantic, tests; test.sh enforces all of it)
`./test.sh` must exit 0 before committing; each failing step prints `FAIL <step>` (missing tool, JDK included =
`SKIP`). build.sh and test.sh find cargo through `back/cargo-env.sh`.
- Format: `cargo fmt --all` (`back/rustfmt.toml`: 120 cols, small heuristics Max, stable options only) and
  `slint-lsp format -i back/window/ui/*.slint` (slint-lsp 1.19.1 in `~/.cargo/bin`; test.sh diffs its output).
- Slint compiler warnings are errors (`build.rs` sets `SLINT_COMPILER_DENY_WARNINGS`), like clippy's.
- .slint DRY (no linter does it; checked by hand 2026-12-27): button keys = `PressKeys`, pill bodies = `PillBody`,
  scroll bars = `ScrollThumb` (inside the one `GlassScroll`: `margin`/`follow-focus` options), icons = glyph.slint's
  `Glyph` (a `GlyphKind` drawn on a 12×12 grid, scaled to its size; marks that fonts may lack — ✓ ✕ ▸ ▾ ▶ ⏸ — are
  glyphs, never characters in a text), site tiles = `SiteTile`, 1px lines = widgets.slint's `Edge`, Ajustes/Acciones
  pages = form.slint's `FormPage` in a `FormWindow`, option rows with a button = `OptionButton`,
  colours in `Theme`/`Glass` (every colour with text on it — popup bodies, the top bar's and footer's gradients — is a Rust
  palette colour checked by the WCAG test; `Glass.sheen-*`), sizes and the button column only in
  theme.slint's `Grid` (`inset`, `target`, `control-h`, `small-h`, `tile`, `tile-gap`, `text-x`, `thumb-w` (scroll
  bar), `picture-w/h`, `picture-gap`, `badge`, `picture-x()`/`row-text-x()`, the menu widths); Ajustes'/Acciones' widths come back to Rust through `WindowState.fit-width`. In the
  window's Rust: `on!` (callback wiring), the windows' hooks given to `new(...)` (`downloads::Hooks`, `on_close`;
  never cells filled in later), `close_with!` (close button + system close request) and `window_slot!`
  (the open window of a kind, `close()`) in lib.rs, frame.rs (`dress`, `follow`, `Sheet`, `fit`), `placement::fit_shown`,
  `view::entry` / `choice` (a pill menu's text + entries) / `step` (chips, tabs) / `row_menu` / `details_text`; a back's
  error reply is never read as an answer (remote.rs `ask_once` gives None, `ask_value` skips it); .slint: widgets.slint's `WindowKeys` (a window's own keys: ⌘W,
  Esc with `escape-closes`, then `more-keys`) and `Shortcut` (`command(e, "f")`, `number(e)` for ⌘1…9), `HoverTip`,
  `Ring`; confirm.slint's `WindowFrame` (WindowKeys + ConfirmSheet of every window), font sizes only in `Fonts`
  (`base`, `small`, `headline`, `help`, `mono`), exported enums (`Tone`, `Bar`, `RowButton`, `ThemeMode`, `PrefSwitch`) instead of ints or
  key strings. Reuse them; a change of look must leave the `--preview` PNGs identical
  unless it means to change them (compare before/after with `cmp`; `settings-keys-scrolled-*` vary run to run).
- Clippy pedantic + rust `unsafe_op_in_unsafe_fn`/`unused_qualifications`, `-D warnings`, macOS and
  x86_64-pc-windows-gnu. Fix warnings for real; the workspace allow list (`back/Cargo.toml`) is short and each line
  says why. A local exception is `#[expect(lint, reason = "…")]`, never a bare allow. Product names for
  doc_markdown go in `back/clippy.toml`.
- UI tests: `window/src/ui_tests.rs` drives the real windows headless (`i-slint-backend-testing`, `Remote::offline`
  recording requests; elements found by accessible label); `window/tests/channel.rs` runs `Remote` ↔ the real
  `BackLink`. A new window behaviour gets a test there. Slint debug info is on in debug builds only (`build.rs`).
- Coverage: cargo-llvm-cov, floor `COVERAGE_FLOOR` in test.sh (84 % lines since 2026-12-27; 84.10 % reached then). Raise it
  with new tests, never lower it to pass. `java_parity.rs` is in `COVERAGE_IGNORE` (test code). Queue tests use
  fake tools through `DownloadQueue::use_tools`.
- Line length: test.sh's "line length" step keeps Java, `.ps1`, Swift and shell files within 120 columns
  (`header.cmd` excepted: its quoted one-liner can't be split).
  `back/target/llvm-cov-target` (~2 GB) is regenerable; delete it when the disk is tight.
- Dependencies: Slint, slint-build and i-slint-backend-testing pinned to `=1.19.1` in `[workspace.dependencies]`;
  the engine uses `windows-sys` on Windows. `cargo machete` (declared but unused deps) and `cargo deny check` (`back/deny.toml`: licences =
  only those in use, permissive + Slint's royalty-free; RustSec advisories, yanked = error, unmaintained reported for
  our direct deps only; crates.io only; our crates `publish = false`). Offline, test.sh checks against the last
  fetched RustSec copy (WARN). A new advisory on a direct dep: replace it (chrono → jiff, ttf-parser → skrifa,
  2026-12-27); one deep in Slint's tree is not reported (`unmaintained = "workspace"`) — a real vulnerability there
  still is: update Slint, or `ignore` it in deny.toml with the reason.

## Idle cost (user: "que apenas se sienta en RAM y CPU")
Measured idle, window closed, 2026-12-26: Rust back **5.5 MB physical footprint**, 7 threads, 0 % CPU (the Java back
it replaced: 64 MB, 21 threads) + the Swift helper ~10 MB. Keep it so:
- No windows in the back at all (they are the front's, `instatray-window`, started only when asked or with
  `frontAtStart`). Front measured 2026-12-26, release, the user's real list (62 rows): downloads window **47–48 MB**,
  steady (the Java front: 126 MB at open, 177 MB after 45 s), **0.2 % CPU idle**; debug vs fake_back: hidden 10 MB,
  with Ajustes also open ~90 MB. Software renderer chosen for this (femtovg: 61 vs 43 MB). "Cerrar interfaz" /
  closing the window gives all of it back.
- Every repaint is a whole-window software render + present (~30 ms at 2x): nothing may change twice a second for
  nothing. The 500 ms poll replaces a list model only when its contents differ (`frame::update` / `changed()`: a new
  `ModelRc` always counts as a change), and no text field gets focus on show (a blinking cursor alone = 3.5 %
  CPU). Check with `SLINT_DEBUG_PERFORMANCE=refresh_lazy,console` against fake_back (`status yt:1 DONE` first: a
  downloading row animates at 25 fps on purpose).
- Clipboard: the Swift helper checks `NSPasteboard.changeCount` each second and prints `clip` (once at start too);
  `intake.rs` `poll` reads the clipboard (helper `read`) only after one. Windows: `GetClipboardSequenceNumber` each second.
- The worker waits on `Pending`'s condvar with no tick: until notified (enqueue/resume/tools done) or the next
  retry's `notBefore`. Published dates are looked up one at a time, only while idle.
- The window's 500 ms poll and 40 ms animation stop when hidden (`downloads.rs` `hide`), restart in `show()`.

## Hard-won constraints (do not regress)
- **Launcher must detach the back** (`nohup … &`), never `exec` (from the Java days: on macOS 26 a process that
  *is* the bundle process never got its NSStatusItem shown; the item is the Swift helper's now, but keep it detached).
- **TCC prompts block the thread that touches the folder** (the first access to ~/Downloads or a hard link in
  ~/Documents from a new binary): never on the tray's thread or the control/channel thread — the Rust back's first
  run asked for both (2026-12-26).
- Because the launcher exits, single-instance is enforced in-app via the loopback port 48623 (`channel.rs`).
- **TCC**: this app cannot *list* `~/Documents` (neither can its child `find`), but files can be created/deleted by
  exact path. Partial cleanup on cancel therefore deletes the paths yt-dlp announced (`[download] Destination:`)
  plus `.part`/`.ytdl`, after `Processes.killAndWait` — a dying yt-dlp re-creates the `.part` if you delete too early.
- Never touch `~/Downloads` on a UI thread (the front's or the tray's): the first access triggers the TCC prompt and
  blocks it.
- `--print after_move:filepath` implies quiet mode, which hides progress: keep `--no-quiet --progress --newline` and the
  `PROG downloaded total` progress template. Video+audio formats download as two files: weight 90/10 (`instatray.core.Progress`).
- Pass yt-dlp a *filtered copy* of the cookies (`Fetch` writes it with `Cookies.writeDomain`): only the site's domains. Never print cookie values.
- "Copiar enlace" (row menu, and Acciones → Video → Enlace, user asked) = `copy` op → `copy_to_clipboard_silently` (sets intake's `last_clip`) so the watcher doesn't re-download it.
- `.app` launched from Finder has a minimal PATH: binaries are resolved from `platform.rs` `bin_dirs` explicitly.
- Keep `-S vcodec:h264,res,acodec:aac` + `--recode-video mp4` (QuickTime on Apple Silicon can't play AV1/VP9/webm; recode only
  runs when the file isn't mp4 already), `--no-playlist`, `--match-filter !is_live`; channel/live URLs never match.
- Requirements are installed automatically (user request). In-app: `toolsetup/` `ensure_tools` (missing tools) and a weekly
  `brew upgrade` of yt-dlp + gallery-dl (`upgrade_tools_if_stale`); both go through `run_install`, which holds the queue (`Gate.hold` → `tools_busy`) so the worker doesn't start downloads.
  `HOMEBREW_NO_AUTO_UPDATE=1` on every brew call; upgrades refresh explicitly. `upgrade_steps` (`Step`, `holds()`): `update`, `outdated`, `deps`, `fetch` run with the queue going (a bottle took 9 min once and the rows just said "en cola"), only `upgrade` holds it; rows and tooltip then say so (`toolsBusy`). Never `fetch --deps`: it brings build deps (llvm, rust: ~700 MB).
- YouTube needs `deno` on PATH and the user's YouTube cookies (without them YouTube answers "confirm you're not a bot").
- X without cookies: yt-dlp's "No video could be found in this tweet" is X hiding a sensitive post's video from a
  guest → `Fetch.failure` / `fetch::failure` turns NO_VIDEO into LOGIN_NEEDED for `Site.X` when the request has no cookies (user's posts
  said "no video" after the x.com cookie file left Downloads).
- macOS "Ver": QuickTime is sandboxed (`assets.movies.read-write` + user-selected files only). Opened by this app
  (`open`, and in the Java days Desktop.open) a file in ~/Documents was denied (no permission to pass on) → "not compatible";
  asking Finder via AppleScript is refused too ("(null) does not have permission"). `opener.rs` `playable_path` hard-links the
  file into `~/Movies/.InstaTray-play/` (same inode, no space; emptied on each use) and opens that. Other volumes /
  link failure → the original path.
- `Failure.classify` reads every kept line (the last 400), not just the last one: an Instagram carousel of photos fails item by item ("No video formats found!") and ends with "[download] Finished downloading playlist", which alone read as a failure worth retrying (Unichat tried one for days). Every `ERROR:` saying no video formats = `NO_VIDEO_IN_POST` (`FetchTest` "photosOnly").
- YouTube's "This video is unavailable" / "has been removed" / "is no longer available" = `NOT_FOUND` (`Failure` `GONE`, both
  engines; it was retried as a network failure, 2026-12-28). Only those whole sentences: "unavailable" alone also
  reads "Service Unavailable" and blocks that pass.

## Verifying without screen-recording/accessibility permissions
`screencapture` works since 2026-10-26 (permission granted): `screencapture -x -R X,0,W,30 out.png` with X/W of the
menu-bar item from the Swift CGWindowList list below (2 px per point). System Events may still be denied. Also:
- **Control channel** (loopback 48623, one line): `printf 'queue\n' | nc -w 3 127.0.0.1 48623` →
  `running | yt:ID Descargando 38% | …`. Also `tooltip`, `get TEXT`, `pause`, `resume`, `top KEY`, `cancel KEY`,
  `remove KEY` (out of the list, like the row 🗑 / "Quitar"), `notice` (`KIND | keys`) / `accept` (the window's notice card),
  `front` (connected/none), `closefront`, `playable FILE` (Ver's ~/Movies link), `menu` (opens the menu-bar menu, again closes it: capture the
  click highlight); an empty line shows the window.
- **Window renders**: `back/target/debug/instatray-window --preview DIR` (headless, Slint software renderer at 2x;
  downloads light/dark/Fallidas/Detalles/search/narrow/empty/notice/confirm, Ajustes and Acciones pages, light in
  Spanish and dark in English; sample rows = the back's own `Job`s through its wire + query code). Read the PNGs.
- **Live window without the real back**: `back/target/debug/examples/fake_back 0` (prints its port) →
  `instatray-window --port N --show` (`--settings`, `--actions ID` open those too); fake_back's text commands
  (`calls`, `pref KEY`, `percent KEY N`, `event NAME`…) show what the window asked for.
- **Log**: the tray's `refresh` logs `Tray icon -> PALETTE:badge:fillStep`; cleanup logs `Deleted partial …`.
- **Swift CGWindowList**: layer-25 windows = menu-bar items (count with app running vs. not; all are owned by
  Control Center on macOS 26); windows owned by the front's (`instatray-window`) pid = app windows (check `onscreen`).
- `Links.find()`, `Cookies.find()`, `Cookies.writeSite()`, `Fetch.command()` are public static → testable headless with a tiny main.
- Clean up after tests: test videos in the videos folder, their keys in `downloaded.txt`, their rows in `jobs.tsv`.

## Languages (Spanish + English)
- Code writes the **Spanish** text; it is the key of its English line in `lang/en/<owner>.tsv` (`spanish<TAB>english`,
  same %-placeholders). One table per owner, its header names the modules / .slint files: `tray` (back's menu-bar
  item, frontlink, log, intake), `queue` (queue.rs + reasons), `tools` (toolsetup/), `shared` (shared `job.rs`: statuses, `COOKIES_NEEDED`…, `names.rs`),
  `downloads` (the downloads window: downloads/view/query_view/words + downloads/rows/notice.slint), `confirm` (the
  sheets of every window: yes/no and the link sheet), `settings` (Ajustes, pickers, quality names), `actions` (Acciones). A new string
  goes into the table of the screen that shows it; a text shown by several goes where it is defined. Back: `lang::t("…")`, `lang::f("… %s", x)`, `lang::key("…")` (marks a literal
  translated where it is shown); `back/shared/lang_tables.rs` reads the tables (included by `back/shared/build.rs`, which builds them
  into the binary, and `back/window/build.rs`); a Spanish key with two lines fails the build. Plurals = two keys.
- Window: the same `instatray::lang` for texts built in Rust; `.slint` files use `@tr("…")` only for fixed text (no
  `{}`: texts with values are built in Rust with `lang::f` and passed as properties). `back/window/build.rs` turns
  the tables into one bundled gettext `.po` (Spanish = source language). `look.rs` applies the choice to both:
  `lang::force` + `slint::select_bundled_translation` — retried on every refresh until Slint accepts it (before the
  first window exists Slint refuses, then picks the system language itself). Live change, no restart.
- `back/shared/src/lang_check.rs` (a test of the shared crate, child of `lang.rs`: reuses its `parse`;
  no JDK) fails on any literal without an English line, unused lines, placeholder mismatches, or an `@tr` with `{}`
  (a Spanish text with two lines already failed the build). It scans `back/app/src` and `back/shared/src` (`**/*.rs` up to
  `#[cfg(test)]`: `t`, `lang::t/f/key`, `Message::new`, `.status`) and `back/window` (`src/**/*.rs`: the same with
  `key` instead of `.status`; `ui/**/*.slint`: `@tr`). Every new UI string needs its English line.
- Ajustes → Apariencia → Idioma (setting `language`: system/es/en; Sistema = Spanish only if the system's first
  preferred language is Spanish). Tests and previews pick a language explicitly (`look::set_english`); the dark
  --preview renders are English.
- Job.message is saved as data (`Message`: jobs.tsv column 6, plain Spanish text or JSON) and worded where shown,
  so it follows the language; older plain-text lines convert only when they are a whole table entry.
  `Message::new("…")` counts as a literal for `lang_check.rs`, like `lang::t`/`lang::f`.
- launcher.sh / setup.command / windows scripts pick the language the same way (settings file, else system).

## Conventions
- Code, comments, logs in English; UI strings in Spanish + English (`lang`); README in Spanish.
- `icon-states.png` / `icon-palettes.png` are rendered by `instatray-icon sheet DIR`; regenerate them after a
  change of look.
