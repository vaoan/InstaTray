# InstaTray back ↔ front protocol (version 1)

InstaTray runs as two processes:

- **back**: the menu-bar / notification-area item and its menu, clipboard watcher, queue, downloads, settings,
  history, notifications. It is the app; it runs alone just fine.
- **front**: the downloads window, Ajustes and Acciones. It holds no state: everything it shows comes from the back,
  everything it does is a request to the back. Closing it stops nothing.

This document is the contract between them. Both are Rust crates that never depend on each other: the back is
`back/app` (`backlink.rs` answers the ops, `frontlink.rs` takes the front's hello and sends the events, `channel.rs`
the port and the text commands' listener, `main.rs` the text commands), the front is `back/window`,
`instatray-window`, Rust + Slint (`remote.rs` sends the ops, `mirror.rs` keeps the copy of the state, `front.rs` acts
on the events). What both read is the `back/shared` crate: `ops.rs` (`Op` and `Event`: every op and event name, never
spelled as a free string; a test checks `Op` against the table below and `Event` against Lifecycle), `wire.rs` (every shape, its writer `x` next
to its reader `read_x`, each with a round-trip test: the hello lines, the requests and their fields, the replies,
the `state` (`wire::State`), the rows, the filter, the notes of a row's output; no field name is spelled elsewhere;
`wire::Side` names the two ends), `channel.rs` (the port), `replies.rs` (the answers' data), `message.rs`
(`Message`: a text as data, see Messages), `job.rs` (`Row`: a row as it crosses), `query.rs` (`Request`: the filter,
and the search), `prefs.rs` (the choices, their keys: `prefs::key`), `lang.rs` (the texts), `names.rs` and `time.rs`
(site names, paths, sizes and dates, as both word them), `b64.rs` (the thumbnails' PNGs). The back sends data, never texts
for the window: the window words everything itself. The window's tests (`remote.rs`, against a fake listener) check the front's half,
`back/window/tests/channel.rs` runs it against the real back;
`back/app/examples/fake_back.rs` (real channel code, fake hosts; `fake_back 0` prints its port) serves a live
window (`instatray-window --port N --show`) for checks by hand. Keep all of them in step with this file.

## Transport

- TCP on the loopback address only (`127.0.0.1`), port **48623**. The back listens; it is also how a second launch of
  the app finds the first.
- UTF-8, one message per line (`\n`). Every message is one JSON object. Writers never put a raw newline inside a
  message (JSON escapes them).
- Unknown fields are ignored; unknown ops get `{"id":N,"error":"unknown op …"}`; unknown events are ignored. Add
  fields rather than change them.
- A connection whose first line does not start with `{` is a one-shot text command for terminals and tests
  (`queue`, `tooltip`, `get TEXT`, `pause`, `resume`, `top KEY`, `cancel KEY`, `remove KEY`, `notice`, `accept`,
  `menu`, `front` (connected/none), `closefront`, `playable FILE` (what "Ver" would open); an empty line = show the window): one line in, one line out, then closed. See CLAUDE.md.

## Lifecycle

1. The back starts (login item, the app's launcher). If the setting `frontAtStart` is on (default off) it starts a
   front, hidden. "Mostrar ventana" / a second launch / a click on the Windows icon: the connected front gets
   `show`, or a new front is started showing its window.
2. The front connects and sends `{"hello":"front","v":1}`. The back answers `{"hello":"back","v":1,"pid":1234}`.
   `v` is the protocol version (`wire::VERSION`); a side that sees another one logs it and goes on (fields are only
   ever added). Only one front at a time: a new one makes the back send `quit` to the old one.
3. Requests from the front carry `id` (a positive integer, unique on the connection) and `op`. Replies carry the
   same `id`. Most ops have exactly one reply; those marked *multi* send several and the last one has `"end":true`.
   Ops marked *async* reply later (after work that may take seconds); the front must not block on them.
4. Events from the back carry `ev` and no `id`:
   - `{"ev":"show"}`: show the downloads window (build it if needed) and bring it to the front.
   - `{"ev":"quit"}`: exit now (menu "Cerrar interfaz", "Salir del todo", another front connected).
5. When the connection closes, the front exits. The back keeps running. Closing the window also ends the front
   (the back sees the connection close), unless `frontAtStart` is on: then it only hides.

The back starts the front as `instatray-window [--show]` from its own folder (macOS: `Contents/MacOS/`; Windows:
`InstaTrayWindow.exe`, else cargo's `instatray-window.exe`). `--port N` (default 48623) is for tests; the back
only needs the front to connect.

## Rows (jobs)

```json
{"id":17,"created":1766700000000,"site":"YOUTUBE","key":"yt:abc","url":"https://youtu.be/abc",
 "status":"DOWNLOADING","percent":45,"message":"","files":["/Users/me/Documents/Videos/x.mp4"],"page":"",
 "attempt":0,"title":"Pan casero","published":"20261220","author":"horse dentist","speed":"2.1 MB/s","eta":"0:12","bytes":-1,
 "missing":false,"notBefore":0,"downloaded":0}
```

- `id`: unique while the back runs (not saved; a new back numbers again). Requests name rows by it.
- `site`: an `instatray.core.Site` enum name. `status`: `QUEUED`, `DOWNLOADING`, `DONE`, `FAILED`, `CANCELLED`.
- `percent`: 0–100, -1 unknown. `bytes`: size of the first file, -1 unknown. `missing`: DONE but the file is gone.
- `downloaded`: when it was downloaded (epoch ms); 0 = not downloaded, or saved by a version that didn't keep it.
- `published`: when the site published the video, `YYYYMMDD`; `""` not known yet (the back may still look it up),
  `"-"` it can't be known.
- `author`: who posted the video (yt-dlp's uploader, else channel, creator, uploader id); `""` not known yet (the back
  may still look it up), `"-"` the site doesn't say or it can't be asked (gallery-dl sites).
- `notBefore`: epoch ms before which a waiting retry won't start (same clock: same machine).
- In a later `state` a row's fields replace the copy's; an absent or unknown `status` keeps the one it had (a newer
  back's status), any other absent field is its empty value.
- `message`: why the row ended as it did, or waits for a retry: a message (see Messages), `""` none.

## Messages

What the back has to say about a row (`message`) or an install (`installTools`' `progress`) crosses as data, never
as a finished sentence: the front words it in its own language, at the moment it shows it (so changing the language
re-words it). A message is either

- a string: a Spanish text with no arguments, translated through the shared tables (`lang/en/*.tsv`) if it is a
  whole entry, else shown as it is (a tool's own words); or
- `{"t":"Falló (%s). Reintento %d/%d en %s","a":[{"t":"No existe, se borró o es privado"},"1","2",{"t":"%d s","a":["30"]}]}`: `t`,
  the Spanish template (the key of its English line, `%s`/`%d` filled in order, `%%` = `%`), and `a`, its
  arguments, each one
  - a string: plain text (a number, a file name, a tool's words), never translated;
  - `{"p":"/Users/me/Documents/Videos/x.mp4"}`: a path, shown as the front shows paths ("Documentos/Videos/x.mp4");
  - `{"t":…,"a":[…]}` (`a` only when there are any): a message, worded in the same language.

An argument the front can't read counts as an empty text (the others keep their places). `shared/src/message.rs`
words them (`Message::text`); `wire::message` / `read_message` write and read them.

## Ops

| op | request fields | reply |
|---|---|---|
| `state` | `filter` (optional): `{"status","text","site","author","sort"}` | see below |
| `output` | `job` | `{"text"}` the tool output of the row (only asked while Detalles shows it; see "Output"); an unknown `job`: `{"text":""}` |
| `submit` | `text` | *async*, handled in the order sent: `{"found":true|false}` (false: no supported link in it; absent is read as false) |
| `submitCopied` | — | *async*, in the same order as `submit`: the same with what is on the clipboard (its text, and the page of a rich copy): `{"found":true|false}` (false: nothing to download there; the window then asks for a link) |
| `acceptNotice`, `dismissNotice` | — | `{}` |
| `top` | `job` | `{}` moves a waiting row to the top of the queue (next to start) |
| `cancel`, `retry`, `remove`, `deleteFiles`, `redownload` | `job` | `{}` |
| `cancelAll` | — | `{}` |
| `removeFinished` | `jobs` (ids) | `{}` |
| `set` | `key`, `value` | `{}` (see Settings) |
| `openFolder` | — | `{}` opens the videos folder |
| `reveal` | `path` | `{}` shows the file in Finder / Explorer |
| `open` | `url` | `{}` opens a URL or plays a file ("Ver") |
| `copy` | `text` | `{}` puts it on the clipboard without the watcher downloading it |
| `checkFiles` | — | `{}` re-checks finished rows' files (→ `missing`, `bytes` in later states) |
| `thumbnail` | `job` | *async*: `{"png":base64}` the picture of the row's video, a PNG of 128 × 72 (`replies::THUMB_W`/`THUMB_H`: 64 × 36 pt at 2x, cut to fill), the system's own (macOS Quick Look; else ffmpeg's frame), or `""` when there is none (no file, not a video, an unknown `job`). The back makes them one at a time and keeps them in its state folder (`thumbs/`), never in memory; the front asks only while its window shows, for the rows the list shows |
| `inspect` | `job` | *async multi*: `{"file","exists","fileHeight","setting","ownSetting","plannedHeight","original"}`, first with `plannedHeight` -1 (`Inspection::ASKING`: the site not asked yet), then the site's answer (`"end":true`); a gallery-dl site (`"original":true`: the site's own files, nothing to ask) gets only the first, with `plannedHeight` 0, then `{"end":true}`; an unknown `job` gets only `{"end":true}` (a reply without `exists` is no inspection) |
| `extractAudio` | `job` | *async*: `{"outcome":"SAVED|ALREADY_THERE|NO_AUDIO|NO_FFMPEG|NO_FILE|FAILED","file","codec","encoder","tried"}`; an unknown `job` = `NO_FILE` |
| `findResidue` | — | *async*: `{"files":[paths],"bytes","folderUnreadable"}` |
| `deleteResidue` | `files` | *async*: `{"count","bytes"}` what was deleted; the back re-checks every path |
| `cookieRows` | — | *async*: `{"rows":[{"site","file","chosen","on"}]}` (`file`: the one the site uses, picked or found in Downloads, or `null`) |
| `autostart` | — | *async*: `{"state":"OFF|ON|OTHER|UNAVAILABLE","other"}` |
| `setAutostart` | `on` | *async*: same as `autostart` |
| `missingTools` | — | `{"tools":["ffmpeg",…]}` |
| `installTools` | — | *async multi*: `{"progress":message}`… (see Messages), then `{"end":true}` |

Any reply may instead be `{"id":N,"error":"text"}` (today: an unknown op). It ends the request, *multi* ones too;
the front logs it.

### Output

`output`'s `text` is the row's tool output, one line each, as the tool printed it (the tool's own words, never
translated), except two kinds of lines the front words in its own language:

- `FOUND …` (`wire::FOUND_PREFIX` = the engine's `fetch::FOUND_PREFIX`, the catch-all's probe: `extractor · format · protocol · resolution ·
  bytes · url`): "Encontrado por …";
- `[InstaTray] ` + a message's JSON object (`wire::note`, see Messages): what InstaTray adds (an automatic retry, a
  conversion to mp4). A line with that prefix that isn't JSON (an older one) is shown as it is.

### `state`

```json
{"id":3,"paused":false,"toolsBusy":false,
 "notice":{"kind":"ALREADY_DONE","links":[{"site":"TIKTOK","key":"tt:1","url":"https://…"}]},
 "prefs":{"watching":"true","subfolders":"false","embeds":"false","fast":"true","notifications":"true",
          "maxRetries":"2","retryDelaySec":"30","quality":"BEST","quality.YOUTUBE":"P720","site.KICK":"off",
          "cookies.X":"/Users/me/x.txt","videosDir":"/Users/me/Documents/Videos","appearance":"system",
          "thumbnails":"on","language":"system","details":"false","frontAtStart":"false","sort":"NEWEST"},
 "queue":[17,18],"finished":[12,9,4],"jobs":[{…row…}],
 "filtered":{"shown":[18,9],"counts":{"ALL":2,"DOWNLOADING":0,"QUEUED":1,"DONE":1,"FAILED":0},
             "sites":[{"site":"YOUTUBE","count":1},{"site":"TIKTOK","count":1}],
             "authors":[{"name":"horse dentist","count":1}]}}
```

- `queue`: downloading first, then waiting, in order. `finished`: newest first.
- `jobs`: only rows that changed since the previous `state` **on this connection** (all of them the first time).
  The front keeps its copy by `id`, updates it in place, and drops ids that are in neither list.
- `notice`: links the watcher did not download (`ALREADY_DONE`, `COPIED_BEFORE`), or `null`.
- `prefs`: every choice in `settings.properties` form (key → string; the general ones always, with their defaults
  filled in), plus `watching` (not saved). Absent keys mean the default (`quality.<SITE>` absent = the general
  quality, `site.<SITE>` absent = on, `cookies.<SITE>` absent = the file found in Downloads).
- The front asks for `state` every 500 ms while the window is visible (not at all while hidden), and right after
  each request whose effect it shows (one `state` on its way at a time).

### Filters (`filter` in `state`)

The window's list is decided by the back. The front sends what the user chose with every `state`; the back answers
`filtered` (only when a `filter` was sent):

- `status`: the chip, `ALL`, `DOWNLOADING`, `QUEUED`, `DONE` or `FAILED` (FAILED includes CANCELLED).
- `text`: the search box, plain words (`back/shared/src/query.rs`; the window's previews run the same code), accents and
  case ignored, all conditions must hold:
  - a site name (`youtube`, `tiktok`, `x`/`twitter`…): only those sites, several = any of them;
  - `hoy|today`, `ayer|yesterday` (calendar days, local time), `semana|week` (7 days), `mes|month` (30),
    `año|year` (365), by the row's `downloaded`, else `created`;
  - `borrados|borrado|missing`: rows with `missing`;
  - `@name` / `@"two words"`: rows whose `author` contains it (never `""`/`"-"`), several = any of them;
  - `-word` / `-"a phrase"`: rows that don't contain it; `"a phrase"`: that exact text;
  - any other word: must appear in the title, author, url, key, page, message (Spanish or translated), site name
    or file name.
- `site`: a `Site` name, or `""` = all (the window's site menu).
- `author`: an exact `author`, or `""` = all (the window's author menu).
- `sort`: `NEWEST`, `OLDEST` (by `downloaded`, else `created`), `PUBLISHED_NEWEST`, `PUBLISHED_OLDEST` (rows without a date, `""` or
  `"-"` alike, last, newest download first),
  `TITLE` (empty titles last), `SIZE` (largest first). Only finished rows are sorted; unfinished ones stay on top in
  queue order.

`filtered.shown` are the row ids to list, in order. `counts` are per chip with the text and menus applied (what
each chip would show) (the line over the list saying what was understood is the window's own:
`query_view::summary_line`, from the shared `query::parse`).
`sites` (`[{"site":"X","count":2},…]`) and
`authors` (`[{"name":"horse dentist","count":2},…]`) are what the two menus offer, most rows first, each counted
with the text and the *other* menu applied (not the chip); `authors` holds at most 50, always including the chosen
one.

### Settings (`set`)

`value` is a string in the form of `prefs` above (numbers and booleans are accepted and read as their text), or
`null` (or a blank string) = remove the key (back to the default). A value the back can't read counts as the
default too (as in settings.properties); a value that changes nothing is ignored. `paused` (`"true"|"false"`) is
the queue, not a choice: not saved.
`watching`, `subfolders`, `embeds`, `fast`, `notifications`, `notifyDone`, `details`, `frontAtStart`: `"true"|"false"`.
`maxRetries` (0–5; more is read as 5), `retryDelaySec`: integers. `quality`: a `Quality` name (`BEST`, `P2160` … `P360`).
`appearance`: `system|light|dark`. `thumbnails`: `off|on|both` (the rows' picture: the site's tile only, the
video's picture with a small tile on it, or the tile and then the picture). `language`: `system|es|en`. `videosDir`: a path. `sort`: a sort name (above).
`quality.<SITE>`: a Quality name, or `null` = follow the general one. `site.<SITE>`: `"off"`, or `null` = on (the
watcher ignores sites that are off). `cookies.<SITE>`: a cookie file path, or `null` = the one found in Downloads.
Unknown keys are ignored.

The back saves every setting. Appearance and language are also applied by the front itself (it paints the
windows); the back relabels its menu.
