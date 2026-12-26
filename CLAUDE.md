# InstaTray — notes for Claude

macOS menu-bar app (Java/AWT + Swing), also Windows (notification area; see "Windows" below), that watches the clipboard for video links of 30 sites (`Site` +
`Links.RULES` in the engine library `core/`) and downloads them through its own ordered queue with one of two engines
(`Site.engine()`): yt-dlp for video sites, gallery-dl for artists' own platforms (Pixiv, FANBOX, Fantia, DeviantArt,
Misskey, Mastodon). Two catch-all sites (`OTHER` = yt-dlp, `OTHER_GALLERY` = gallery-dl limited to
`Probe.CREATOR_PLATFORMS`) take any other URL the libraries accept; see "Catch-all sites" below. Each site uses the newest `*cookie*.txt` in
`~/Downloads` whose name mentions it (`Cookies.find`). Output: one folder, default `~/Documents/Videos`, user-changeable,
optional per-site subfolders. History keys are `ig:`, `yt:`, `x:`, `twclip:`, `twvod:` + id.
User-facing docs (Spanish) are in README.md — keep it in sync with every feature change.

## Back and front (two processes; user asked, 2026-12-26)
The user wants the interface fully closable with everything still working, and plans to rewrite parts in a more
memory-efficient language later (the back first, probably): keep the channel language-neutral and documented.
- **Back** = `InstaTray` (main, no args): menu-bar item + menu (user: the icon stays with the back), clipboard,
  queue, downloads, choices, history, notifications. Never builds a window. `FrontLink` owns the front: starts it
  with its own java + JVM options (own class-data archive `instatray-front.jsa`), takes its connection
  (`ControlChannel.Handoff`), sends `show`/`quit`. `BackLink` answers one connection from `BackLink.Back` = the four
  hosts + `Prefs`.
- **Front** = `InstaTray --front [--show]` → `Front`: DownloadsWindow, SettingsDialog, ActionsDialog over
  `RemoteHost` (implements the four hosts; `prefs()` is a `Prefs` whose `Store` sends `set` and whose values come
  from each `state`'s `prefs`, `Prefs.refresh`). Holds no state; exits when the connection closes.
- Channel = **`PROTOCOL.md`** (the contract: JSON lines on loopback 48623, `src/Json.java` codec, shapes in
  `src/Wire.java`, tested end to end by `test/RemoteTest.java`). Any change to what crosses it goes into
  PROTOCOL.md + Wire + RemoteTest. A connection whose first line is `{` + hello is the front; anything else is the
  old one-line text command. `set` keys = settings.properties keys (`Prefs.apply`, `Prefs.snapshot`) + `paused`.
- Hidden front at start when `frontAtStart` (Ajustes → Inicio → "Cargar también la ventana", default OFF since
  2026-12-26: user chose memory over an instant window — measured idle: back 25 MB + hidden front 47 MB vs back only);
  "Mostrar ventana"/second launch/Windows double-click → `show` event or a new front with `--show`. Menu (TrayUi):
  "Cerrar interfaz" (`quit` event; also control `closefront`) and "Salir del todo". Front stderr → `front.log`.
- macOS won't let the front (started in the background) take focus: `Front.raise()` = always-on-top for 400 ms,
  then show again (the very first ordering-in right after launch can be lost).
- Pickers (folder, cookie file) run in the front (`RemoteHost.chooseVideosDir/chooseCookieFile`) and set the pref.
- Windows: same design (javaw + jar); untested on a real Windows like the rest.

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
- The app is small parts wired in `src/InstaTray.java` (user asked for clean/DRY/SOLID/KISS, 2026-12-21; it was one
  2,200-line class). Keep it so: a new feature goes in the part that owns it, or in a new one; nothing but wiring
  and the control channel's commands (`control()`) goes back into `InstaTray`.
  - `Prefs` — everything chosen in Ajustes + the tray switches, in memory; each setter saves its key (`Prefs.Store`:
    `DISK` = `Settings`, `memory()` for previews/tests) and tells `onChange(key)` listeners. The windows read and
    change it directly (no pass-through methods). `watching` is session-only.
  - `TrayUi` (implements `Ui`) — icon, menu, status line, badge, tooltip (`tooltip()`, throttled `refreshTooltip()`),
    notifications, native helper/AWT fallback. Reads the queue through `TrayUi.Source`.
  - `DownloadQueue` (implements `QueueHost`, `TrayUi.Source`, `ToolSetup.Gate`) — jobs list (jobs.tsv), `pending`
    + the worker thread (`takeNext` → `download` → `fetch` / `finish` / `fail`), history (downloaded.txt), retries,
    `reasonText` (the `Fetch.*` reasons in the user's words). `cancel()` interrupts the worker only while it is
    inside `Fetch.run` (`fetchLock`/`fetching`). Tested without the worker in `DownloadQueueTest`.
  - `LinkIntake` (implements `IntakeHost`) — clipboard watcher (`poll`), `handle(text, force)`, pasted pages
    (`pageLinks`), the catch-all `Probe`, the notice of skipped links, `copyToClipboardSilently`.
  - `ToolSetup` — finding (`findBin`, `locate()` → `Tools` for Fetch, `toolEnvironment()`, `libraryPython`),
    installing and upgrading the tools (`ensureTools`, `installTools`, `upgradeSteps`, `runInstall`), Homebrew's
    own install, `connectPixiv()`. Reaches the app through `Ui` and `ToolSetup.Gate` only.
  - `Setup` (implements `SetupHost`: cookies rows, residue, autostart, tools, folder/cookie pickers) and `JobFiles`
    (implements `ActionsHost`: `inspect`, `extractAudio`) — the slow answers the dialogs ask for, given on the EDT.
  - `CookieFiles` (chosen file vs Downloads), `ControlChannel` (single instance + the loopback port), `Opener`
    (open/reveal/`playablePath`), `Proc` (every process the app runs or starts: never `new ProcessBuilder` elsewhere,
    except the long-running ones — tools with live output, ffmpeg, the native helper), `Pickers`, `Settings`
    (settings.properties), `Log` (`Log.to(null)` in tests: never write into the user's log), `SiteNames`
    (`display`/`folderName`/`label`), `Format` (`bytes`, `path`, `found`).
  - Host interfaces are split by who asks: `QueueHost` + `IntakeHost` (DownloadsWindow), `ActionsHost` + `QueueHost`
    (ActionsDialog), `SetupHost` + `Prefs` (SettingsDialog). `PreviewHost` implements all four for `--preview`.
    The windows never open files themselves: `QueueHost.open/reveal/openFolder/output` (defaults = local, the
    front's `RemoteHost` sends them to the back).
  - Widgets, one file each: `PillButton` (+ `paintButton`, `ellipsize`), `Switch`, `Choice`, `Chip`, `Glyph`,
    `GlassPanel`, `GlassScrollBar`, `PlaceholderField`, `NoticeBanner`, `JobRows` (the list, its renderer and mouse;
    `JobRows.Clicks`), `Form` (cards/option rows of both dialogs), `Menus`, `Dialogs` (confirm), `Fonts`, `Previews`,
    `Keys` (window shortcuts; `closeWith` = Esc + ⌘W).
- `src/Job.java` — one download: `id` (session-unique, how the channel names rows), status
  (QUEUED/DOWNLOADING/DONE/FAILED/CANCELLED), percent, retry attempt, `notBefore`, title, `published`, yt-dlp output
  (session only), announced destinations; persisted as TSV (10 columns: 9th title, 10th published `YYYYMMDD`/""/"-";
  older 7/8/9-column lines still load). `bytes` (file size) is computed at load/after download, not saved.
- Publication date (user asked): `Fetch` prints it before downloading → `Listener.published`; older DONE rows get
  it from `DownloadQueue.startPublishedDates` (`Fetch.publishedDate`), one at a time, only while idle, 3 s apart; no
  answer = retried next start (could be the network), gallery-dl sites = "-". Shown in the row ("publicado
  20/12/2026") and used by the published sorts.
- Search and order (user asked: "un filtro complejo que en el front se debe poder ver sencillo"): `JobQuery` (words
  → sites (OR) / hoy·ayer·semana·mes·año / borrados / -word / "phrase"; `Sort` NEWEST…SIZE, unfinished rows stay
  on top; setting `sort`) runs in the back: the window's search box + sort `Choice` under the chips call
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
  `<video>.soundN.temp.<ext>`. `ActionsHost.extractAudio`; pure parts in `AudioExtractTest`.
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
  `site.<SITE>=off`, `Prefs.siteOn`; `LinkIntake.handle` skips their links unless `force` (window field, "Descargar enlace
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
  ResidueTest's symbolic-link traps (need a privilege) and hard-link count (`Residues.HAS_LINK_COUNT`). Expected
  paths are built with `Paths.get(…)`, never written with "/".
- `src/AeroIcon.java` — procedural Liquid Glass squircle icons (name kept from the old orbs); one `Palette` per `Site` with the same enum name (`AeroIcon.palette(site)`; kept out of the library).
- `src/NativeBar.java` + `src/InstaTrayBar.swift` (→ `Contents/Resources/InstaTrayBar`, built by `swiftc` in build.sh):
  the menu-bar item drawn natively (user wanted the least margin: TrayIcon is 45pt wide = 21pt + Java's fixed 12pt
  each side; native variable-length item around the 22pt icon = 38pt, the 8pt each side is macOS's own item spacing). Line protocol on
  stdin (`icon` base64 PNG, `tip`, `menu` snapshot, `open` = click it, for capturing the highlight) / stdout
  (`click <index>`). Must stay variable-length: a fixed length drew the click highlight off-centre (user noticed). The AWT PopupMenu stays the model,
  mirrored by a 500 ms EDT timer; clicks fire the AWT item's listeners. Helper missing or dead → AWT TrayIcon.
  Icon size unchanged (user: "el icono que se mantenga como estaba").
- `src/Autostart.java` — Ajustes → Inicio → "Abrir al iniciar sesión" (user asked for it, also to find and remove
  the login entry of another copy). Windows: `Startup\InstaTray.lnk` (same as install.ps1) + scan of the Startup
  folder and HKCU `Run` for anything opening an InstaTray.jar, via PowerShell `-EncodedCommand` (Java's quoting
  breaks scripts with quotes). macOS: `~/Library/LaunchAgents/local.instatray.plist` (`open InstaTray.app`); login
  items added by hand need Automation permission to read, so they are ignored. The switch is on for ON and OTHER
  (another copy); a click on OTHER repoints to the running copy. Never rewritten automatically (a dev build would
  steal it). The macOS half is untested on a real Mac (written on Windows, 2026-12-04).
- `src/Platform.java` — everything macOS/Windows-specific, pure and tested with the OS as an argument
  (`PlatformTest`): state dir, default videos dir, tool lookup dirs + exe names, PATH for tools, absolute-path
  detection in tool output (`C:\`, UNC), Windows dark mode from the registry, reveal/open/console commands,
  winget ids and pip commands.
- `windows/` — sources of the Windows package: `header.cmd` + `install.ps1` / `uninstall.ps1` (UTF-8, no BOM).
  build.sh glues header + script into one `.cmd` each (user asked: no .ps1 in the zip, nobody knows how to open
  them): the header runs the rest of its own file as PowerShell, read as UTF-8; `$env:INSTATRAY_CMD` = the .cmd.
  Zip layout: only `Install InstaTray.cmd` at the top (obvious what to click; it says to unzip first when run from
  inside the zip), `files/` = jar, `AeroIcon --ico`, `Uninstall InstaTray.cmd`. File names and script comments in English (user asked); the messages follow the app's language. The scripts are never run as
  .ps1 files. Result: `dist/InstaTray-Windows.zip` (git-ignored). Parse-check: `pwsh` is installed via Homebrew.
- `src/launcher.sh` → `Contents/MacOS/InstaTray`: checks Homebrew/openjdk/yt-dlp/ffmpeg/deno, `brew install`s what is
  missing (log: `setup.log`), then starts java detached. No Homebrew → dialog + `setup.command` in Terminal (official
  installer needs the admin password). Test hooks: `INSTATRAY_FORCE_INSTALL="deno"`, `INSTATRAY_FAKE_NO_BREW=1`.
- `src/setup.command` → `Contents/Resources/`: installs Homebrew + requirements, reopens the app.
- State in `~/Library/Application Support/InstaTray/`: `settings.properties`, `jobs.tsv` (last 200, unfinished jobs
  resume on start), `downloaded.txt`, `instatray.log`. (The filtered cookie copy is a temp file Fetch deletes after each download.)

## Build / run
- `./build.sh` — compiles `core/src` + `src` (no Maven) with Homebrew JDK (`/opt/homebrew/opt/openjdk`), renders icon, builds and ad-hoc signs
  `InstaTray.app`, copies it to `~/Applications/InstaTray.app` and symlinks `~/Documents/InstaTray.app` there.
  **Never run the app from the repo** (it is inside ~/Documents): macOS silently refuses such an app every hard link
  touching ~/Documents (EPERM, no prompt; writes still work), which broke "Ver" (2026-12-26; the identical bundle
  outside Documents works). Diagnose with control `playable FILE`.
- Quit the running copy first: `pkill -f InstaTray.jar`.

## gallery-dl specifics
- Run with `-o output.mode=terminal -o output.shorten=false -o downloader.progress=0`: pipe mode prints no progress
  and terminal mode would truncate paths to 80 columns. Output is read with `Fetch.readSegment()` (splits on `\r` and `\n`).
  Lines: `  /path` = file starting (→ destinations + tooltip name), ` 45%  1.2MB 300kB/s` = progress,
  `✔ /path` / `* /path` = saved, `# /path` = already there.
- `--filter` keeps only video/animation extensions (zip = Pixiv ugoira, `--ugoira mp4`); non-mp4 results go through
  `Fetch.toPlayableMp4()` (ffmpeg → H.264/AAC). Filename `{category}_{id}{num:?_//}.{extension}`.
- Pixiv needs `gallery-dl oauth:pixiv` once (token cached by gallery-dl); no menu item (user removed it): the first Pixiv
  download failing for lack of a token opens Terminal (`ToolSetup.connectPixiv()`, once per session).
- Deliberately NOT supported (re-host others' work without permission): Kemono, Coomer, nhentai, ExHentai, Hitomi,
  manga aggregators, boorus. Never add `generic:impersonate` / anti-bot workarounds, and don't reuse
  `cf_clearance`/browser cookies or impersonation to get past Cloudflare or similar blocks.

## Catch-all sites
- `Links.otherCandidates()` picks URLs no rule matched and whose host isn't a named site's (so profiles/channels/live
  pages of named sites stay ignored), skipping bare home pages; max 5 per clipboard change.
- `LinkIntake.linksIn()` → `Probe.links()` runs `YT_DLP_PROBE` / `GALLERY_DL_PROBE` with each formula's own Python (shebang of the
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
- Window link field (`IntakeHost.submit`) and tray "Descargar enlace copiado ahora" call `LinkIntake.handle(text, force=true)`:
  re-download allowed and EMBED allowed even with `embeds` off (`linksIn(text, embeds || force)`). Control channel `get TEXT` does the same.

## Windows
- Windows support added 2026-10-26, never tested on a real Windows (no Windows VM available): keep the logic in
  `Platform` with unit tests, and preview with `java -Dos.name="Windows 11" … DownloadsWindow --preview DIR`.
- Tools: Java/Python/ffmpeg/deno via winget (`windowsTools()`); yt-dlp + gallery-dl in the app's venv
  `%LOCALAPPDATA%\InstaTray\tools` (pip), because the catch-all probes import their Python packages — the standalone
  .exe builds can't run them. `libraryPython()` = the venv's python.exe on Windows. Never use the python.exe under
  WindowsApps (Store alias); `findWinget()` checks that alias explicitly (file checks may not see it).
- Tool processes get `PYTHONUTF8=1` (gallery-dl's "✔" and non-Latin titles), PATH joined with ";".
- AWT TrayIcon only (no native helper); double-click opens the window; notifications = `displayMessage`;
  folder picker = JFileChooser (FileDialog can't pick folders); system LookAndFeel only on Windows.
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
  "Borrar"/"Quitar" never delete files. Follows system light/dark mode unless Ajustes → Tema fixes one.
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
Measured idle, window closed (2026-12-21): ~33 MB RSS, ~0.1 % CPU, ~3 wakeups/s, 21 threads, ~1.3 s CPU to start
(was 55–62 MB growing, 0.3 %, 21 wakeups/s, 42 threads, 24 s). Keep it so:
- launcher.sh JVM flags: SerialGC, -Xmx256m, Min/MaxHeapFreeRatio 10/30 (heap given back), TieredStopAtLevel=1,
  AutoCreateSharedArchive in the state dir (`instatray.jsa`). Not on Windows (untested there).
- No windows in the back at all (they are the front's, built on first show). The "instance" control thread is NOT
  a daemon — it is what keeps the back alive (the native bar holds no AWT resource; with only daemon threads AWT
  shut the app down after a few seconds). Same in the front: `back-link` is non-daemon while it waits hidden.
- Measured 2026-12-26 with the split: back ~48 MB while looking up dates; a front with its window open ~128 MB
  (IOSurface/Java2D) — "Cerrar interfaz" gives all of it back.
- Clipboard: the Swift helper checks `NSPasteboard.changeCount` each second and prints `clip` (once at start too);
  `LinkIntake.poll` reads the clipboard only after one (`TrayUi.clipboardMayHaveChanged`). No helper → 1 s polling.
- Native menu mirrored on change (`menuChanged()` after setLabel/setState) + 15 s safety timer, not every 500 ms.
- The window's 500 ms poll stops when hidden, restarts in `show()`. The worker waits on `pending` with no tick:
  until notified (enqueue/resume/tools done) or the next retry's `notBefore`.

## Hard-won constraints (do not regress)
- **Launcher must detach java** (`nohup java … &`), never `exec`. On macOS 26 a java process that *is* the bundle
  process never gets its NSStatusItem shown; detached it works.
- Because the launcher exits, single-instance is enforced in-app via a loopback `ServerSocket` on port 48623.
- **TCC**: this app cannot *list* `~/Documents` (neither can its child `find`), but files can be created/deleted by
  exact path. Partial cleanup on cancel therefore deletes the paths yt-dlp announced (`[download] Destination:`)
  plus `.part`/`.ytdl`, after `Fetch.killAndWait()` — a dying yt-dlp re-creates the `.part` if you delete too early.
- Never touch `~/Downloads` on the EDT: the first access triggers the TCC prompt and blocks the UI thread.
- `--print after_move:filepath` implies quiet mode, which hides progress: keep `--no-quiet --progress --newline` and the
  `PROG downloaded total` progress template. Video+audio formats download as two files: weight 90/10 (`instatray.core.Progress`).
- Pass yt-dlp a *filtered copy* of the cookies (`Fetch` writes it with `Cookies.writeDomain`): only the site's domains. Never print cookie values.
- "Copiar enlace" uses `copyToClipboardSilently()` (sets `lastClip`) so the watcher doesn't re-download it.
- `.app` launched from Finder has a minimal PATH: binaries are resolved from `Platform.binDirs()` explicitly.
- Keep `-S vcodec:h264,res,acodec:aac` + `--recode-video mp4` (QuickTime on Apple Silicon can't play AV1/VP9/webm; recode only
  runs when the file isn't mp4 already), `--no-playlist`, `--match-filter !is_live`; channel/live URLs never match.
- Requirements are installed automatically (user request). In-app: `ToolSetup.ensureTools()` (missing tools) and a weekly
  `brew upgrade yt-dlp`; both go through `runInstall()`, which holds the queue (`Gate.hold` → `toolsBusy`) so the worker doesn't start downloads.
  `HOMEBREW_NO_AUTO_UPDATE=1` on every brew call; upgrades refresh explicitly. `upgradeSteps`: `update`, `outdated`, `deps`, `fetch` run with the queue going (a bottle took 9 min once and the rows just said "en cola"), only `upgrade` holds it; rows and tooltip then say so (`toolsBusy`). Never `fetch --deps`: it brings build deps (llvm, rust: ~700 MB).
- Compiled with `--release 21` so any recent Homebrew openjdk runs it; the launcher resolves java via `brew --prefix`.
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
- **Log**: `TrayUi.refresh()` logs `Tray icon -> PALETTE:badge:fillStep`; cleanup logs `Deleted partial …`.
- **Swift CGWindowList**: layer-25 windows = menu-bar items (count with app running vs. not; all are owned by
  Control Center on macOS 26); windows owned by the java pid = app windows (check `onscreen`).
- `Links.find()`, `Cookies.find()`, `Cookies.writeSite()`, `Fetch.command()` are public static → testable headless with a tiny main.
- Clean up after tests: test videos in the videos folder, their keys in `downloaded.txt`, their rows in `jobs.tsv`.

## Languages (Spanish + English)
- `src/Lang.java`: code writes the **Spanish** text through `Lang.t("…")` / `Lang.f("… %s", x)`; the Spanish text is
  the key of its English line in `lang/en/<Source>.tsv` (one table per source file, `spanish<TAB>english`, same
  %-placeholders; build.sh/test.sh concatenate them into `en.tsv` on the classpath). `Lang.key("…")` marks a literal
  translated later where it is shown (enum labels, PillButton labels); `Lang.text/tip/upper/item` remember the key so
  `Lang.relabel` redoes them when the language changes (live, no restart). `Lang.ordinal(n)`; plurals = two keys.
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
