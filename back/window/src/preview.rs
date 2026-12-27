//! `instatray-window --preview DIR`: PNG pictures of the window in sample states, drawn headless by Slint's
//! software renderer at 2x (as a Retina screen shows it), light in Spanish and dark in English (port of
//! DownloadsWindow.main + PreviewHost.java). The sample rows are the back's own Job objects, turned into a "state"
//! by the back's wire and query code, so the pictures go through the same path as the real thing.

use crate::actions::{self, Actions};
use crate::downloads::{self, Downloads};
use crate::remote::{Query, Remote};
use crate::settings::{self, Settings};
use crate::wire::Obj;
use instatray::autostart;
use instatray::hosts::{AudioOutcome, AudioResult, CookieRow, Inspection, Residue};
use instatray::job::{self, Filter, Job, JobRef, Notice, NoticeKind, Status};
use instatray::query::{self, Menus};
use instatray_engine::{Link, Quality, Site};
use serde_json::{json, Value};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, PhysicalSize, Rgb8Pixel};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

/// What a picture shows besides the sample rows.
#[derive(Clone, Debug)]
#[expect(clippy::struct_excessive_bools, reason = "independent traits of a sample picture")]
pub struct Fixture {
    pub jobs: bool,
    pub dark: bool,
    pub details: bool,
    pub watching: bool,
    /// The download hasn't reported a percentage yet (the indeterminate sweep).
    pub starting: bool,
    /// The queue on hold while the tools update, and the notice card.
    pub notice: bool,
    pub folder: String,
}

impl Default for Fixture {
    fn default() -> Fixture {
        Fixture {
            jobs: true,
            dark: false,
            details: false,
            watching: true,
            starting: false,
            notice: false,
            folder: "Documentos/Videos".into(),
        }
    }
}

/// Java's String.hashCode, so the sample links read as the Java previews' did.
fn java_hash(s: &str) -> i32 {
    s.encode_utf16().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(i32::from(c)))
}

fn job(site: Site, key: &str, at: i64, status: Status, title: &str) -> JobRef {
    let j = Job::new(Link::new(site, key.into(), format!("https://embed.ejemplo.com/video/{}", java_hash(key))), at);
    {
        let mut s = j.state();
        s.status = status;
        s.title = title.into();
    }
    j
}

/// The sample rows (PreviewHost.java): one downloading, one waiting, one done, two failed.
fn sample(f: &Fixture, now: i64) -> (Vec<JobRef>, Vec<JobRef>) {
    if !f.jobs {
        return (Vec::new(), Vec::new());
    }
    let dl = job(Site::YOUTUBE, "yt:1", now, Status::DOWNLOADING, "Cómo hacer pan casero en 10 minutos");
    {
        let mut s = dl.state();
        s.percent = if f.starting { -1 } else { 45 };
        s.speed = "2.1 MB/s".into();
        s.eta = "0:12".into();
    }
    let waiting = job(Site::INSTAGRAM, "ig:2", now, Status::QUEUED, "Reel de @fulano");
    let done = job(Site::TIKTOK, "tt:3", now - 5 * 60_000, Status::DONE, "Baile viral #fyp");
    {
        let mut s = done.state();
        s.author = "bailarina_23".into();
        s.published = "20261220".into();
        s.files = vec!["/tmp/baile.mp4".into()];
        s.bytes = 12_582_912;
    }
    let f1 = job(Site::OTHER, "ytdl:Generic:4", now - 20 * 60_000, Status::FAILED, "");
    f1.state().message = "No deja bajar este video fuera de su página".into();
    f1.add_output("[generic] Extracting URL: https://embed.ejemplo.com/video/123");
    f1.add_output("ERROR: HTTP Error 403: Forbidden");
    let f2 = job(Site::INSTAGRAM, "ig:5", now - 60 * 60_000, Status::FAILED, &"Un título larguísimo ".repeat(15));
    f2.state().message = "Faltan las cookies de Instagram".into();
    (vec![dl, waiting], vec![done, f1, f2])
}

/// A whole "state" reply as the back would send it for this query (backlink.rs's `state()`).
pub fn fixture_state(q: &Query, f: &Fixture) -> Obj {
    fixture(q, f).0
}

/// The state, and each row's tool output by id (what "output" answers).
pub fn fixture(q: &Query, f: &Fixture) -> (Obj, HashMap<u64, String>) {
    let now = instatray::time::now_ms();
    let (queue, finished) = sample(f, now);
    let all = job::ordered(&queue, &finished);
    let menus = Menus { site: q.site, author: q.author.clone() };
    let r = query::run(q.status, &q.text, q.sort, &menus, &all, now);
    let mut counts = Obj::new();
    for x in Filter::VALUES {
        counts.insert(x.name().into(), r.counts.get(&x).copied().unwrap_or(0).into());
    }
    let notice = f.notice.then(|| Notice {
        kind: NoticeKind::ALREADY_DONE,
        links: vec![Link::new(Site::TIKTOK, "tt:3".into(), "https://www.tiktok.com/@a/video/3".into())],
    });
    let lang = if f.dark { "en" } else { "es" };
    let outputs = all.iter().map(|j| (j.id, j.output_text())).collect();
    let state = instatray::wire::obj(json!({
        "paused": false,
        "toolsBusy": f.notice,
        "videosFolder": f.folder,
        "notice": instatray::wire::notice(notice.as_ref()),
        // fixed choices, so the pictures don't depend on the machine: 1080p in general, YouTube at 720p
        "prefs": {"quality": "P1080", "quality.YOUTUBE": "P720", "watching": f.watching.to_string(),
                  "details": f.details.to_string(), "appearance": if f.dark { "dark" } else { "light" },
                  "language": lang, "sort": q.sort.name(), "videosDir": "/Users/me/Documents/Videos"},
        "queue": queue.iter().map(|j| j.id).collect::<Vec<_>>(),
        "finished": finished.iter().map(|j| j.id).collect::<Vec<_>>(),
        "jobs": all.iter().map(instatray::wire::job).collect::<Vec<Value>>(),
        "filtered": {
            "shown": r.shown.iter().map(|j| j.id).collect::<Vec<_>>(),
            "counts": counts,
            "summary": r.summary,
            "sites": r.sites.iter().map(|(s, n)| json!({"site": s.name(), "count": n})).collect::<Vec<_>>(),
            "authors": r.authors.iter().map(|(a, n)| json!({"name": a, "count": n})).collect::<Vec<_>>(),
        },
    }));
    (state, outputs)
}

struct Headless {
    window: Rc<MinimalSoftwareWindow>,
    start: Instant,
}

impl Platform for Headless {
    fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
        Ok(self.window.clone())
    }

    fn duration_since_start(&self) -> Duration {
        self.start.elapsed()
    }
}

/// One picture of the window.
struct Shot {
    name: &'static str,
    fixture: Fixture,
    filter: Filter,
    width: u32,
    search: &'static str,
    /// The row Detalles shows.
    select: Option<i32>,
    /// A yes/no sheet: the file to delete (Enter = No), or None.
    confirm: Option<&'static str>,
    /// The sheet asking to take a download with this title off the list (Enter = Yes).
    remove: Option<&'static str>,
    /// Pointer steps before the picture (a menu opened, a tooltip showing).
    pointer: &'static [Pointer],
}

const TAB: char = '\t';
const RIGHT: char = '\u{F703}';
const DOWN: char = '\u{F701}';
const MENU: char = '\u{F735}';

/// A pointer step in a picture, at logical coordinates.
#[derive(Clone, Copy, Debug)]
pub enum Pointer {
    Click(f32, f32),
    RightClick(f32, f32),
    /// Rests there until the tooltip shows.
    Hover(f32, f32),
    /// A key pressed and released (Tab, arrows, Space…): `n` times.
    Key(char, usize),
    /// A key with Shift held.
    ShiftKey(char),
}

/// Plays the steps on the headless window (popups are drawn inside the window, as on the real one).
fn play(window: &Rc<MinimalSoftwareWindow>, steps: &[Pointer]) {
    use slint::platform::PointerEventButton as B;
    let at = |x: f32, y: f32| slint::LogicalPosition::new(x, y);
    for s in steps {
        slint::platform::update_timers_and_animations();
        // a frame first: the items must have their geometry before they can be hit
        window.request_redraw();
        window.draw_if_needed(|_| {});
        match *s {
            Pointer::Click(x, y) | Pointer::RightClick(x, y) => {
                let button = if matches!(s, Pointer::Click(..)) { B::Left } else { B::Right };
                window.dispatch_event(WindowEvent::PointerMoved { position: at(x, y) });
                window.dispatch_event(WindowEvent::PointerPressed { position: at(x, y), button });
                window.dispatch_event(WindowEvent::PointerReleased { position: at(x, y), button });
            }
            Pointer::Key(k, n) => {
                for _ in 0..n {
                    window.dispatch_event(WindowEvent::KeyPressed { text: k.into() });
                    window.dispatch_event(WindowEvent::KeyReleased { text: k.into() });
                }
            }
            Pointer::ShiftKey(k) => {
                let shift: slint::SharedString = slint::platform::Key::Shift.into();
                window.dispatch_event(WindowEvent::KeyPressed { text: shift.clone() });
                window.dispatch_event(WindowEvent::KeyPressed { text: k.into() });
                window.dispatch_event(WindowEvent::KeyReleased { text: k.into() });
                window.dispatch_event(WindowEvent::KeyReleased { text: shift });
            }
            Pointer::Hover(x, y) => {
                window.dispatch_event(WindowEvent::PointerMoved { position: at(x - 2.0, y) });
                window.dispatch_event(WindowEvent::PointerMoved { position: at(x, y) });
                std::thread::sleep(Duration::from_millis(560));
                slint::platform::update_timers_and_animations();
            }
        }
    }
}

pub fn run(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    instatray::log::to(None);
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless { window: window.clone(), start: Instant::now() }))
        .map_err(|e| format!("{e:?}"))?;
    window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 2.0 });

    let light = Fixture::default();
    let dark = Fixture { dark: true, ..Fixture::default() };
    let shot = |name, fixture: &Fixture, filter, width, search| Shot {
        name,
        fixture: fixture.clone(),
        filter,
        width,
        search,
        select: None,
        confirm: None,
        remove: None,
        pointer: &[],
    };
    let narrow =
        Fixture { folder: "/Volumes/Disco externo/Mis videos descargados/<red social>".into(), ..light.clone() };
    let notice = Fixture { notice: true, ..light.clone() };
    let shots = [
        shot("downloads-light.png", &light, Filter::ALL, 720, ""),
        shot("downloads-dark.png", &dark, Filter::ALL, 720, ""),
        shot("downloads-failed-filter-dark.png", &dark, Filter::FAILED, 720, ""),
        Shot { select: Some(3), ..shot("downloads-details-dark.png", &Fixture { details: true, ..dark.clone() }, Filter::ALL, 720, "") },
        shot("downloads-search-light.png", &light, Filter::ALL, 720, "instagram -fulano"),
        shot("downloads-search-none-dark.png", &dark, Filter::ALL, 720, "zzz"),
        shot("downloads-starting-light.png", &Fixture { starting: true, ..light.clone() }, Filter::DOWNLOADING, 720, ""),
        shot("downloads-narrow-failed-light.png", &narrow, Filter::FAILED, 660, ""),
        shot("downloads-narrow-dark.png", &Fixture { dark: true, ..narrow.clone() }, Filter::ALL, 660, ""),
        shot("downloads-empty-light.png", &Fixture { jobs: false, watching: false, ..light.clone() }, Filter::ALL, 720, ""),
        shot("downloads-notice-light.png", &notice, Filter::ALL, 720, ""),
        shot("downloads-notice-narrow-dark.png", &Fixture { dark: true, ..notice.clone() }, Filter::ALL, 660, ""),
        Shot { confirm: Some("/tmp/baile.mp4"), ..shot("downloads-confirm-light.png", &light, Filter::ALL, 720, "") },
        Shot { confirm: Some("/Users/me/Documents/Videos/New_beta_patch_-_fool_and_necrobinder_changes_[v2955796750]_extra_long_name_without_spaces.mp4"), ..shot("downloads-confirm-long-narrow-dark.png", &dark, Filter::ALL, 660, "") },
        Shot { remove: Some("Un título larguísimo Un título larguísimo Un título larguísimo Un título larguísimo de verdad"), ..shot("downloads-confirm-remove-light.png", &light, Filter::ALL, 660, "") },
        // the popups: menus, the row's context menu, tooltips
        Shot { pointer: &[Pointer::Click(285.0, 107.0)], ..shot("popup-sites-light.png", &light, Filter::ALL, 720, "") },
        Shot { pointer: &[Pointer::Click(430.0, 107.0)], ..shot("popup-authors-dark.png", &dark, Filter::ALL, 720, "") },
        Shot { pointer: &[Pointer::Click(580.0, 107.0)], ..shot("popup-sort-narrow-light.png", &light, Filter::ALL, 660, "") },
        Shot { pointer: &[Pointer::Click(620.0, 107.0)], ..shot("popup-sort-dark.png", &dark, Filter::ALL, 720, "") },
        Shot { pointer: &[Pointer::RightClick(200.0, 270.0)], ..shot("popup-row-menu-light.png", &light, Filter::ALL, 720, "") },
        Shot { pointer: &[Pointer::RightClick(260.0, 380.0)], ..shot("popup-row-menu-edge-dark.png", &dark, Filter::ALL, 660, "") },
        Shot { pointer: &[Pointer::Hover(110.0, 107.0)], ..shot("popup-search-tip-light.png", &light, Filter::ALL, 720, "") },
        Shot { pointer: &[Pointer::Hover(600.0, 107.0)], ..shot("popup-sort-tip-dark.png", &dark, Filter::ALL, 660, "") },
        Shot { pointer: &[Pointer::Hover(349.0, 162.0)], ..shot("popup-actions-tip-light.png", &light, Filter::ALL, 720, "") },
        Shot { pointer: &[Pointer::Hover(700.0, 52.0)], ..shot("popup-settings-button-dark.png", &dark, Filter::ALL, 720, "") },
        // the keyboard: Tab through the toolbar, the chips, a menu opened with Space, the list and its menu
        Shot { pointer: &[Pointer::Key(TAB, 3)], ..shot("keys-tab-settings-dark.png", &dark, Filter::ALL, 720, "") },
        Shot { pointer: &[Pointer::Key(TAB, 4), Pointer::Key(RIGHT, 1)], ..shot("keys-chips-light.png", &light, Filter::ALL, 720, "") },
        Shot { pointer: &[Pointer::Key(TAB, 8), Pointer::Key(' ', 1), Pointer::Key(DOWN, 2)], ..shot("keys-sort-menu-light.png", &light, Filter::ALL, 720, "") },
        Shot { pointer: &[Pointer::Key(TAB, 9), Pointer::Key(DOWN, 1), Pointer::ShiftKey(DOWN)], ..shot("keys-list-dark.png", &dark, Filter::ALL, 720, "") },
        Shot { pointer: &[Pointer::Key(TAB, 9), Pointer::Key(DOWN, 2), Pointer::Key(MENU, 1), Pointer::Key(DOWN, 1)], ..shot("keys-row-menu-light.png", &light, Filter::ALL, 720, "") },
        Shot { pointer: &[Pointer::Key(TAB, 2)], confirm: Some("/tmp/baile.mp4"), ..shot("keys-confirm-tab-dark.png", &dark, Filter::ALL, 720, "") },
    ];
    // INSTATRAY_PREVIEW_ONLY=part: only the pictures whose name has it (quicker while working on one)
    let only = std::env::var("INSTATRAY_PREVIEW_ONLY").unwrap_or_default();
    for s in shots.iter().filter(|s| s.name.contains(&only)) {
        render(&window, s, &dir.join(s.name))?;
    }
    for dark in [false, true] {
        settings_shots(&window, dir, dark)?;
        actions_shots(&window, dir, dark)?;
    }
    Ok(())
}

fn render(window: &Rc<MinimalSoftwareWindow>, s: &Shot, out: &Path) -> Result<(), String> {
    let q = Query { status: s.filter, text: s.search.into(), ..Query::default() };
    crate::look::set_english(s.fixture.dark); // the back writes the summary in its language: the same one
    let (state, outputs) = fixture(&q, &s.fixture);
    let remote = Remote::offline(
        &state,
        q,
        Box::new(move |op, req| {
            let id = crate::wire::num(req, "job", 0) as u64;
            (op == "output")
                .then(|| instatray::wire::obj(json!({"text": outputs.get(&id).cloned().unwrap_or_default()})))
        }),
    );
    let d = Downloads::new(&remote).map_err(|e| e.to_string())?;
    let (w, h) = (s.width, 488);
    window.set_size(PhysicalSize::new(w * 2, h * 2));
    d.ui.set_search_text(s.search.into());
    d.preview(s.filter, s.select);
    let sample =
        || crate::wire::Job::read(&instatray::wire::obj(json!({"id": 1, "site": "TIKTOK", "key": "tt:3"}))).unwrap();
    if let Some(file) = s.confirm {
        let mut j = sample();
        j.files = vec![file.into()];
        d.ui.set_confirm_question(crate::view::delete_file_question(&j));
        d.ui.set_confirm_yes_default(false);
        d.ui.set_confirm_open(true);
    }
    if let Some(title) = s.remove {
        let mut j = sample();
        j.title = title.into();
        d.ui.set_confirm_question(crate::view::remove_question(&[&j]));
        d.ui.set_confirm_yes_default(true);
        d.ui.set_confirm_open(true);
    }
    // a moment of the bars' animation, so the shimmer and the sweep show
    d.ui.global::<crate::Anim>().set_shimmer(0.55);
    d.ui.global::<crate::Anim>().set_sweep(0.3);
    play(window, s.pointer);
    let done = draw(window, w, h, out);
    // the pointer leaves: nothing stays hovered for the next picture
    window.dispatch_event(WindowEvent::PointerExited);
    let _ = d.ui.hide();
    drop(d);
    downloads::forget();
    done
}

/// The window as it is now, w×h points at 2x.
fn draw(window: &Rc<MinimalSoftwareWindow>, w: u32, h: u32, out: &Path) -> Result<(), String> {
    let only = std::env::var("INSTATRAY_PREVIEW_ONLY").unwrap_or_default();
    if !out.to_string_lossy().contains(&only) {
        return Ok(());
    }
    window.set_size(PhysicalSize::new(w * 2, h * 2));
    slint::platform::update_timers_and_animations();
    let (pw, ph) = (w as usize * 2, h as usize * 2);
    let mut pixels = vec![Rgb8Pixel::new(0, 0, 0); pw * ph];
    window.request_redraw();
    window.draw_if_needed(|r| {
        r.render(&mut pixels, pw);
    });
    println!("{}", out.display());
    write_png(out, pw as u32, ph as u32, &pixels)
}

fn write_png(out: &Path, w: u32, h: u32, pixels: &[Rgb8Pixel]) -> Result<(), String> {
    let file = std::fs::File::create(out).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    let mut writer = enc.write_header().map_err(|e| e.to_string())?;
    let data: Vec<u8> = pixels.iter().flat_map(|p| [p.r, p.g, p.b]).collect();
    writer.write_image_data(&data).map_err(|e| e.to_string())
}

// ---------------------------------------------------------------- Ajustes and Acciones

/// PreviewHost.java's answers for Ajustes: cookies for two sites, a site turned off, two tools missing, the login
/// entry on, no leftovers (or some, for the question).
fn setup_answer(op: &str, leftovers: bool) -> Option<Obj> {
    let w = |v: Value| Some(instatray::wire::obj(v));
    match op {
        "cookiesSummary" => w(json!({"text": "Cookies: Instagram, YouTube"})),
        "cookieRows" => {
            let row = |site: Site, name: &str, file: Option<&str>, chosen, on| CookieRow {
                site,
                name: name.into(),
                file: file.map(Into::into),
                chosen,
                on,
            };
            let rows = [
                row(Site::INSTAGRAM, "Instagram", Some("/tmp/www.instagram.com_cookies.txt"), false, true),
                row(Site::YOUTUBE, "YouTube", Some("/tmp/youtube.txt"), true, true),
                row(Site::TIKTOK, "TikTok", None, false, false),
                row(Site::X, "X", None, false, true),
            ];
            w(json!({"rows": rows.iter().map(instatray::wire::cookie_row).collect::<Vec<_>>()}))
        }
        "autostart" | "setAutostart" => {
            Some(instatray::wire::autostart(&autostart::Status { state: autostart::State::ON, other: String::new() }))
        }
        "missingTools" => w(json!({"tools": ["ffmpeg", "deno"]})),
        "findResidue" => Some(instatray::wire::residue(&if leftovers {
            Residue {
                files: vec!["/tmp/a.part".into(), "/tmp/b.part-Frag3".into()],
                bytes: 734_003_200,
                folder_unreadable: false,
            }
        } else {
            Residue::default()
        })),
        _ => None,
    }
}

/// (name, page, height cap, the leftovers' question, keys pressed)
type SettingsShot<'a> = (&'a str, i32, Option<f32>, bool, &'a [Pointer]);

fn settings_shots(window: &Rc<MinimalSoftwareWindow>, dir: &Path, dark: bool) -> Result<(), String> {
    let theme = if dark { "dark" } else { "light" };
    // (page, height cap, the leftovers' question)
    let shots: [SettingsShot; 7] = [
        ("settings", 0, None, false, &[]),
        ("settings-short", 0, Some(480.0), false, &[]),
        ("settings-quality", 1, None, false, &[]),
        ("settings-cookies", 2, None, false, &[]),
        ("settings-confirm", 0, Some(560.0), true, &[]),
        ("settings-keys", 0, Some(480.0), false, &[Pointer::Key(TAB, 3), Pointer::Key(' ', 1), Pointer::Key(DOWN, 1)]),
        ("settings-keys-scrolled", 0, Some(480.0), false, &[Pointer::Key(TAB, 9)]),
    ];
    for (name, page, cap, leftovers, keys) in shots {
        crate::look::set_english(dark);
        let fixture = Fixture { jobs: false, dark, ..Fixture::default() };
        let state = fixture_state(&Query::default(), &fixture);
        let remote = Remote::offline(&state, Query::default(), Box::new(move |op, _| setup_answer(op, leftovers)));
        let sites = vec![Site::INSTAGRAM, Site::YOUTUBE, Site::TIKTOK, Site::TWITCH];
        let s = Settings::new(&remote, sites).map_err(|e| e.to_string())?;
        let _ = s.ui.show();
        s.open();
        s.ui.set_page(page);
        window.set_size(PhysicalSize::new(640 * 2, 800 * 2));
        if let Some(cap) = cap {
            s.ui.set_height_cap(cap);
        }
        if leftovers {
            s.ui.invoke_clean();
        }
        // the window as fit() leaves it: the General tab's height, capped
        let h = s.ui.get_fit_height().min(cap.unwrap_or(f32::MAX)).ceil() as u32;
        window.set_size(PhysicalSize::new(640 * 2, h * 2));
        play(window, keys);
        draw(window, 640, h, &dir.join(format!("{name}-{theme}.png")))?;
        let _ = s.ui.hide();
        drop(s);
        settings::forget();
    }
    Ok(())
}

/// A downloaded Twitch video (ActionsDialog.main's), and what "inspect" answers about it.
fn actions_shots(window: &Rc<MinimalSoftwareWindow>, dir: &Path, dark: bool) -> Result<(), String> {
    let theme = if dark { "dark" } else { "light" };
    let file = "/Users/me/Documents/Videos/New_beta_patch_-_fool_and_necrobinder_changes_[v2955796750].mp4";
    let ins = |exists, file_height, planned| Inspection {
        file: Some(file.into()),
        exists,
        file_height,
        setting: Quality::P720,
        own_setting: true,
        planned_height: planned,
        original: false,
    };
    let saved = AudioResult {
        outcome: AudioOutcome::SAVED,
        file: Some("/Users/me/Documents/Videos/New_beta_patch.m4a".into()),
        codec: "aac".into(),
        encoder: "copy".into(),
        tried: 1,
    };
    // (name, the answer, extract first, ask about deleting the file)
    let shots: [(&str, Inspection, bool, bool, &[Pointer]); 5] = [
        ("actions", ins(true, 1080, 720), false, false, &[]),
        ("actions-same", ins(true, 720, 720), true, false, &[]),
        ("actions-missing", ins(false, 1080, 720), false, false, &[]),
        ("actions-confirm", ins(true, 1080, 720), false, true, &[]),
        ("actions-keys", ins(true, 1080, 720), false, false, &[Pointer::Key(TAB, 3)]),
    ];
    for (name, answer, extract, delete, keys) in shots {
        crate::look::set_english(dark);
        let j = job(
            Site::TWITCH,
            "twvod:2955796750",
            instatray::time::now_ms(),
            Status::DONE,
            "New beta patch - fool and necrobinder changes",
        );
        j.state().files = vec![file.into()];
        let mut state = fixture_state(&Query::default(), &Fixture { jobs: false, dark, ..Fixture::default() });
        state.insert("jobs".into(), json!([instatray::wire::job(&j)]));
        state.insert("finished".into(), json!([j.id]));
        let (ins_reply, audio_reply) = (instatray::wire::inspection(&answer), instatray::wire::audio(&saved));
        let remote = Remote::offline(
            &state,
            Query::default(),
            Box::new(move |op, _| match op {
                "inspect" => Some(ins_reply.clone()),
                "extractAudio" => Some(audio_reply.clone()),
                _ => None,
            }),
        );
        let a = match Actions::new(&remote, j.id) {
            Some(r) => r.map_err(|e| e.to_string())?,
            None => return Err("the sample row is not in the state".into()),
        };
        let _ = a.ui.show();
        a.open();
        window.set_size(PhysicalSize::new(614 * 2, 800 * 2));
        if extract {
            a.ui.invoke_extract();
        }
        if delete {
            a.ui.invoke_delete_file();
        }
        let h = a.ui.get_fit_height().ceil() as u32;
        window.set_size(PhysicalSize::new(614 * 2, h * 2));
        play(window, keys);
        draw(window, 614, h, &dir.join(format!("{name}-{theme}.png")))?;
        let _ = a.ui.hide();
        drop(a);
        actions::forget();
    }
    Ok(())
}
