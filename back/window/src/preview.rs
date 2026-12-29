//! `instatray-window --preview DIR`: PNG pictures of the window in sample states, drawn headless by Slint's software
//! renderer at 2x (as a Retina screen shows it), light in Spanish and dark in English. The sample rows are turned into
//! a "state" by the shared wire and query code, the back's own, so the pictures go through the same path as the real
//! thing.

use crate::actions::{self, Actions};
use crate::downloads::{self, Downloads};
use crate::frame::Frame;
use crate::remote::Remote;
use crate::settings::{self, Settings};
use crate::SettingsTab;
use instatray_engine::{Link, Quality, Site};
use instatray_shared::job::{Filter, JobState, Notice, NoticeKind, Row, Status, COOKIES_NEEDED};
use instatray_shared::lang;
use instatray_shared::message::Message;
use instatray_shared::ops::Op;
use instatray_shared::prefs::{Appearance, Thumbnails};
use instatray_shared::query::{self, Request};
use instatray_shared::replies::{AudioOutcome, AudioResult, CookieRow, Inspection, Residue};
use instatray_shared::replies::{AutostartState, AutostartStatus};
use instatray_shared::wire::{self, Obj};
use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
use slint::platform::{Platform, WindowAdapter, WindowEvent};
use slint::{ComponentHandle, PhysicalSize, Rgb8Pixel, SharedString};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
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
    /// The notice card of links the watcher skipped.
    pub notice: bool,
    /// The queue on hold while the tools update.
    pub tools_busy: bool,
    /// Ajustes → Miniaturas (the finished row gets a sample picture).
    pub thumbnails: Thumbnails,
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
            tools_busy: false,
            thumbnails: Thumbnails::On,
        }
    }
}

/// A sample row: ids are numbered as the back numbers its jobs (unique within the process).
fn job(site: Site, key: &str, at: i64, status: Status, title: &str) -> Row {
    static IDS: AtomicU64 = AtomicU64::new(0);
    Row {
        id: IDS.fetch_add(1, Ordering::Relaxed) + 1,
        link: Link::new(site, key.into(), format!("https://embed.ejemplo.com/video/{key}")),
        created: at,
        state: JobState { status, title: title.into(), ..JobState::default() },
    }
}

/// The sample rows: one downloading, one waiting, then one done and two failed (newest first),
/// and the failed embed's tool output.
fn sample(f: &Fixture, now: i64) -> (Vec<Row>, Vec<Row>, HashMap<u64, String>) {
    if !f.jobs {
        return (Vec::new(), Vec::new(), HashMap::new());
    }
    let mut dl = job(Site::YOUTUBE, "yt:1", now, Status::DOWNLOADING, "Cómo hacer pan casero en 10 minutos");
    dl.percent = if f.starting { -1 } else { 45 };
    dl.speed = "2.1 MB/s".into();
    dl.eta = "0:12".into();
    let waiting = job(Site::INSTAGRAM, "ig:2", now, Status::QUEUED, "Reel de @fulano");
    let mut done = job(Site::TIKTOK, "tt:3", now - 5 * 60_000, Status::DONE, "Baile viral #fyp");
    done.author = "bailarina_23".into();
    done.published = "20261220".into();
    done.files = vec!["/tmp/baile.mp4".into()];
    done.bytes = 12_582_912;
    let mut f1 = job(Site::OTHER, "ytdl:Generic:4", now - 20 * 60_000, Status::FAILED, "");
    f1.message = "No deja bajar este video fuera de su página".into();
    let output =
        "[generic] Extracting URL: https://embed.ejemplo.com/video/123\nERROR: HTTP Error 403: Forbidden".to_string();
    let outputs = HashMap::from([(f1.id, output)]);
    let mut f2 = job(Site::INSTAGRAM, "ig:5", now - 60 * 60_000, Status::FAILED, &"Un título larguísimo ".repeat(15));
    // the back's own reason (queue::reason_message): the row's blue button is then "Ver cookies"
    f2.message = Message::new(COOKIES_NEEDED).arg("Instagram").arg("Instagram");
    (vec![dl, waiting], vec![done, f1, f2], outputs)
}

/// A whole "state" reply as the back would send it for this query (backlink.rs's `state()`).
pub fn fixture_state(q: &Request, f: &Fixture) -> Obj {
    fixture(q, f).0
}

/// The state, and each row's tool output by id (what "output" answers).
pub fn fixture(q: &Request, f: &Fixture) -> (Obj, HashMap<u64, String>) {
    use instatray_shared::prefs::{key, Props};
    let now = instatray_shared::time::now_ms();
    let (queue, finished, outputs) = sample(f, now);
    let all: Vec<Row> = queue.iter().chain(&finished).cloned().collect();
    let r = query::run(q, &all, now);
    let notice = f.notice.then(|| Notice {
        kind: NoticeKind::ALREADY_DONE,
        links: vec![Link::new(Site::TIKTOK, "tt:3".into(), "https://www.tiktok.com/@a/video/3".into())],
    });
    // fixed choices, so the pictures don't depend on the machine: 1080p in general, YouTube at 720p
    let prefs: Props = [
        (key::QUALITY.to_string(), Quality::P1080.name().to_string()),
        (key::of(key::QUALITY, Site::YOUTUBE), Quality::P720.name().into()),
        (key::WATCHING.into(), f.watching.to_string()),
        (key::DETAILS.into(), f.details.to_string()),
        (key::APPEARANCE.into(), if f.dark { Appearance::Dark } else { Appearance::Light }.name().into()),
        (key::THUMBNAILS.into(), f.thumbnails.name().into()),
        (key::LANGUAGE.into(), if f.dark { lang::Choice::En } else { lang::Choice::Es }.name().into()),
        (key::SORT.into(), q.sort.name().into()),
        (key::VIDEOS_DIR.into(), "/Users/me/Documents/Videos".into()),
    ]
    .into();
    let state = wire::state(&wire::State {
        paused: false,
        tools_busy: f.tools_busy,
        notice,
        prefs,
        queue: queue.iter().map(|j| j.id).collect(),
        finished: finished.iter().map(|j| j.id).collect(),
        jobs: all.iter().map(wire::job).collect(),
        filtered: Some(r),
    });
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
    /// The link sheet (Descargar with nothing copied): its text, and whether that text had nothing to download.
    link: Option<(&'static str, bool)>,
    /// Mouse and key steps before the picture (a menu opened, a tooltip showing, the keyboard's focus moved).
    steps: &'static [Step],
}

/// A file name too long for the sheet's column, without a space to wrap at.
const LONG_FILE: &str = "/Users/me/Documents/Videos/New_beta_patch_-_fool_and_necrobinder_changes_[v2955796750]_extra_long_name_without_spaces.mp4";
/// A title too long for the sheet's column.
const LONG_TITLE: &str =
    "Un título larguísimo Un título larguísimo Un título larguísimo Un título larguísimo de verdad";

/// The downloads window's pictures' height (points).
const PICTURE_H: u32 = 488;
const TAB: char = '\t';
const RIGHT: char = '\u{F703}';
const DOWN: char = '\u{F701}';
const MENU: char = '\u{F735}';

/// A step played before a picture: the mouse at logical coordinates, or keys.
#[derive(Clone, Copy, Debug)]
pub enum Step {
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
fn play(window: &Rc<MinimalSoftwareWindow>, steps: &[Step]) {
    use slint::platform::PointerEventButton as B;
    let at = |x: f32, y: f32| slint::LogicalPosition::new(x, y);
    for s in steps {
        slint::platform::update_timers_and_animations();
        // a frame first: the items must have their geometry before they can be hit
        window.request_redraw();
        window.draw_if_needed(|_| {});
        match *s {
            Step::Click(x, y) | Step::RightClick(x, y) => {
                let button = if matches!(s, Step::Click(..)) { B::Left } else { B::Right };
                window.dispatch_event(WindowEvent::PointerMoved { position: at(x, y) });
                window.dispatch_event(WindowEvent::PointerPressed { position: at(x, y), button });
                window.dispatch_event(WindowEvent::PointerReleased { position: at(x, y), button });
            }
            Step::Key(k, n) => {
                for _ in 0..n {
                    chord(window.window(), &[], k);
                }
            }
            Step::ShiftKey(k) => chord(window.window(), &[slint::platform::Key::Shift], k),
            Step::Hover(x, y) => {
                window.dispatch_event(WindowEvent::PointerMoved { position: at(x - 2.0, y) });
                window.dispatch_event(WindowEvent::PointerMoved { position: at(x, y) });
                std::thread::sleep(Duration::from_millis(560));
                slint::platform::update_timers_and_animations();
            }
        }
    }
}

/// A key pressed and released with `modifiers` held (none: a plain key), as the system sends it. The UI tests type
/// with it too.
pub(crate) fn chord(w: &slint::Window, modifiers: &[slint::platform::Key], text: impl Into<SharedString>) {
    let text = text.into();
    let held: Vec<SharedString> = modifiers.iter().map(|m| (*m).into()).collect();
    for m in &held {
        w.dispatch_event(WindowEvent::KeyPressed { text: m.clone() });
    }
    w.dispatch_event(WindowEvent::KeyPressed { text: text.clone() });
    w.dispatch_event(WindowEvent::KeyReleased { text });
    for m in held.into_iter().rev() {
        w.dispatch_event(WindowEvent::KeyReleased { text: m });
    }
}

/// `INSTATRAY_PREVIEW_ONLY=part`: only the pictures whose name has it (quicker while working on one).
fn wanted(name: &str) -> bool {
    static ONLY: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    name.contains(ONLY.get_or_init(|| std::env::var("INSTATRAY_PREVIEW_ONLY").unwrap_or_default()).as_str())
}

/// A video's picture as the back sends them (`replies::THUMB_W` × `THUMB_H`): a sunset over the sea.
fn sample_picture() -> slint::Image {
    use instatray_shared::replies::{THUMB_H, THUMB_W};
    let mut px = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(THUMB_W, THUMB_H);
    let (w, h) = (THUMB_W as f32, THUMB_H as f32);
    for (i, p) in px.make_mut_slice().iter_mut().enumerate() {
        let (x, y) = ((i as u32 % THUMB_W) as f32, (i as u32 / THUMB_W) as f32);
        let t = y / h;
        let sun = ((x - w * 0.62).powi(2) + (y - h * 0.52).powi(2)).sqrt() < h * 0.16;
        let (r, g, b) = if sun && t < 0.6 {
            (255.0, 214.0, 120.0)
        } else if t < 0.6 {
            (250.0 - 90.0 * t, 120.0 + 60.0 * t, 90.0 + 120.0 * t) // sky
        } else {
            (40.0 + 30.0 * t, 70.0 + 20.0 * t, 120.0 - 20.0 * t) // sea
        };
        *p = slint::Rgba8Pixel { r: r as u8, g: g as u8, b: b as u8, a: 255 };
    }
    slint::Image::from_rgba8(px)
}

/// The pictures' file names say their appearance.
fn theme_name(dark: bool) -> &'static str {
    if dark {
        "dark"
    } else {
        "light"
    }
}

/// A picture of the downloads window as it is, nothing opened or pressed.
fn shot(name: &'static str, fixture: &Fixture, filter: Filter, width: u32, search: &'static str) -> Shot {
    Shot {
        name,
        fixture: fixture.clone(),
        filter,
        width,
        search,
        select: None,
        confirm: None,
        remove: None,
        link: None,
        steps: &[],
    }
}

/// The downloads window's pictures.
fn downloads_shots() -> Vec<Shot> {
    let light = Fixture::default();
    let dark = Fixture { dark: true, ..Fixture::default() };
    // the notice card, and the queue's line while the tools update
    let notice = Fixture { notice: true, tools_busy: true, ..light.clone() };
    vec![
        shot("downloads-light.png", &light, Filter::ALL, 720, ""),
        shot("downloads-dark.png", &dark, Filter::ALL, 720, ""),
        shot("downloads-failed-filter-dark.png", &dark, Filter::FAILED, 720, ""),
        Shot {
            select: Some(3),
            ..shot("downloads-details-dark.png", &Fixture { details: true, ..dark.clone() }, Filter::ALL, 720, "")
        },
        shot("downloads-search-light.png", &light, Filter::ALL, 720, "instagram -fulano"),
        shot("downloads-search-none-dark.png", &dark, Filter::ALL, 720, "zzz"),
        shot(
            "downloads-starting-light.png",
            &Fixture { starting: true, ..light.clone() },
            Filter::DOWNLOADING,
            720,
            "",
        ),
        shot("downloads-narrow-failed-light.png", &light, Filter::FAILED, 660, ""),
        shot("downloads-narrow-dark.png", &dark, Filter::ALL, 660, ""),
        // Ajustes → Miniaturas: the site's tile alone, and the tile then the picture
        shot(
            "downloads-pictures-off-light.png",
            &Fixture { thumbnails: Thumbnails::Off, ..light.clone() },
            Filter::ALL,
            720,
            "",
        ),
        shot(
            "downloads-pictures-both-dark.png",
            &Fixture { thumbnails: Thumbnails::Both, ..dark.clone() },
            Filter::ALL,
            660,
            "",
        ),
        shot(
            "downloads-empty-light.png",
            &Fixture { jobs: false, watching: false, ..light.clone() },
            Filter::ALL,
            720,
            "",
        ),
        shot("downloads-notice-light.png", &notice, Filter::ALL, 720, ""),
        shot("downloads-notice-narrow-dark.png", &Fixture { dark: true, ..notice.clone() }, Filter::ALL, 660, ""),
        Shot { confirm: Some("/tmp/baile.mp4"), ..shot("downloads-confirm-light.png", &light, Filter::ALL, 720, "") },
        Shot {
            confirm: Some(LONG_FILE),
            ..shot("downloads-confirm-long-narrow-dark.png", &dark, Filter::ALL, 660, "")
        },
        Shot { remove: Some(LONG_TITLE), ..shot("downloads-confirm-remove-light.png", &light, Filter::ALL, 660, "") },
        Shot { link: Some(("", false)), ..shot("downloads-link-light.png", &light, Filter::ALL, 720, "") },
        Shot {
            link: Some(("https://example.com/nada", true)),
            ..shot("downloads-link-nothing-narrow-dark.png", &dark, Filter::ALL, 660, "")
        },
    ]
    .into_iter()
    .chain(input_shots(&light, &dark))
    .collect()
}

/// The popups (menus, the row's context menu, tooltips) and the keyboard.
fn input_shots(light: &Fixture, dark: &Fixture) -> Vec<Shot> {
    vec![
        // the popups: menus, the row's context menu, tooltips
        Shot { steps: &[Step::Click(285.0, 62.0)], ..shot("popup-sites-light.png", light, Filter::ALL, 720, "") },
        Shot { steps: &[Step::Click(430.0, 62.0)], ..shot("popup-authors-dark.png", dark, Filter::ALL, 720, "") },
        Shot { steps: &[Step::Click(580.0, 62.0)], ..shot("popup-sort-narrow-light.png", light, Filter::ALL, 660, "") },
        Shot { steps: &[Step::Click(620.0, 62.0)], ..shot("popup-sort-dark.png", dark, Filter::ALL, 720, "") },
        Shot {
            steps: &[Step::RightClick(200.0, 225.0)],
            ..shot("popup-row-menu-light.png", light, Filter::ALL, 720, "")
        },
        Shot {
            steps: &[Step::RightClick(260.0, 335.0)],
            ..shot("popup-row-menu-edge-dark.png", dark, Filter::ALL, 660, "")
        },
        Shot { steps: &[Step::Hover(110.0, 62.0)], ..shot("popup-search-tip-light.png", light, Filter::ALL, 720, "") },
        Shot { steps: &[Step::Hover(600.0, 62.0)], ..shot("popup-sort-tip-dark.png", dark, Filter::ALL, 660, "") },
        Shot {
            steps: &[Step::Hover(349.0, 118.0)],
            ..shot("popup-actions-tip-light.png", light, Filter::ALL, 720, "")
        },
        Shot {
            steps: &[Step::Hover(692.0, 26.0)],
            ..shot("popup-settings-button-dark.png", dark, Filter::ALL, 720, "")
        },
        // the keyboard: Tab to Ajustes, the chips, a menu opened with Space, the list and its menu
        Shot { steps: &[Step::Key(TAB, 3)], ..shot("keys-tab-settings-dark.png", dark, Filter::ALL, 720, "") },
        Shot {
            steps: &[Step::Key(TAB, 1), Step::Key(RIGHT, 1)],
            ..shot("keys-chips-light.png", light, Filter::ALL, 720, "")
        },
        Shot {
            steps: &[Step::Key(TAB, 7), Step::Key(' ', 1), Step::Key(DOWN, 2)],
            ..shot("keys-sort-menu-light.png", light, Filter::ALL, 720, "")
        },
        Shot {
            steps: &[Step::Key(TAB, 8), Step::Key(DOWN, 1), Step::ShiftKey(DOWN)],
            ..shot("keys-list-dark.png", dark, Filter::ALL, 720, "")
        },
        Shot {
            steps: &[Step::Key(TAB, 8), Step::Key(DOWN, 2), Step::Key(MENU, 1), Step::Key(DOWN, 1)],
            ..shot("keys-row-menu-light.png", light, Filter::ALL, 720, "")
        },
        Shot {
            steps: &[Step::Key(TAB, 2)],
            confirm: Some("/tmp/baile.mp4"),
            ..shot("keys-confirm-tab-dark.png", dark, Filter::ALL, 720, "")
        },
    ]
}

pub fn run(dir: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(Headless { window: window.clone(), start: Instant::now() }))
        .map_err(|e| format!("{e:?}"))?;
    window.dispatch_event(WindowEvent::ScaleFactorChanged { scale_factor: 2.0 });

    for s in downloads_shots().iter().filter(|s| wanted(s.name)) {
        render(&window, s, &dir.join(s.name))?;
    }
    for dark in [false, true] {
        settings_shots(&window, dir, dark)?;
        actions_shots(&window, dir, dark)?;
    }
    Ok(())
}

fn render(window: &Rc<MinimalSoftwareWindow>, s: &Shot, out: &Path) -> Result<(), String> {
    let q = Request { status: s.filter, text: s.search.into(), ..Request::default() };
    crate::look::set_english(s.fixture.dark);
    let (state, outputs) = fixture(&q, &s.fixture);
    let remote = Remote::offline(
        &state,
        q,
        Box::new(move |op, req| {
            let text = wire::read_job_ref(req).and_then(|id| outputs.get(&id).cloned()).unwrap_or_default();
            (op == Op::Output).then(|| wire::text(&text))
        }),
    );
    let d = Downloads::new(&remote, downloads::Hooks::default()).map_err(|e| e.to_string())?;
    let (w, h) = (s.width, PICTURE_H);
    window.set_size(PhysicalSize::new(w * 2, h * 2));
    d.ui.set_search_text(s.search.into());
    d.preview(s.filter, s.select);
    // what the back would send for the rows with a file
    for j in remote
        .with_mirror(|m| m.shown().into_iter().filter(|j| crate::view::file_there(j)).map(|j| j.id).collect::<Vec<_>>())
    {
        d.set_picture(j, Some(sample_picture()));
    }
    d.reload();
    let sample = || job(Site::TIKTOK, "tt:3", 0, Status::DONE, "");
    if let Some(file) = s.confirm {
        let mut j = sample();
        j.files = vec![file.into()];
        d.ui.open_sheet(crate::view::delete_file_question(&j), false);
    }
    if let Some(title) = s.remove {
        let mut j = sample();
        j.title = title.into();
        d.ui.open_sheet(crate::view::remove_question(&[&j]), true);
    }
    if let Some((text, nothing)) = s.link {
        d.show_link_sheet(text, nothing);
    }
    // a moment of the bars' animation, so the shimmer and the sweep show
    d.ui.global::<crate::Anim>().set_shimmer(0.55);
    d.ui.global::<crate::Anim>().set_sweep(0.3);
    play(window, s.steps);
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

/// The answers for Ajustes: cookies for two sites, a site turned off, two tools missing, the login
/// entry on, no leftovers (or some, for the question).
fn setup_answer(op: Op, leftovers: bool) -> Option<Obj> {
    match op {
        Op::CookieRows => {
            let row =
                |site: Site, file: Option<&str>, chosen, on| CookieRow { site, file: file.map(Into::into), chosen, on };
            let rows = [
                row(Site::INSTAGRAM, Some("/tmp/www.instagram.com_cookies.txt"), false, true),
                row(Site::YOUTUBE, Some("/tmp/youtube.txt"), true, true),
                row(Site::TIKTOK, None, false, false),
                row(Site::X, None, false, true),
            ];
            Some(wire::cookie_rows(&rows))
        }
        Op::Autostart | Op::SetAutostart => Some(wire::autostart(&AutostartStatus::of(AutostartState::ON))),
        Op::MissingTools => Some(wire::tools(&["ffmpeg".into(), "deno".into()])),
        Op::FindResidue => Some(wire::residue(&if leftovers {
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

/// The height Ajustes and Acciones are laid out in before they are measured (taller than any of them).
const FORM_LAYOUT_H: u32 = 800;

/// Ajustes or Acciones as `fit()` leaves them: as wide as they ask, as tall as their content (at most `cap`), after
/// `before` (what the shot presses) and `keys`.
fn draw_form<C: Frame>(
    window: &Rc<MinimalSoftwareWindow>,
    ui: &C,
    cap: Option<f32>,
    before: impl FnOnce(),
    keys: &[Step],
    out: &Path,
) -> Result<(), String> {
    let w = ui.state().get_fit_width() as u32;
    window.set_size(PhysicalSize::new(w * 2, FORM_LAYOUT_H * 2));
    if let Some(cap) = cap {
        ui.state().set_height_cap(cap);
    }
    before();
    let h = ui.state().get_fit_height().min(cap.unwrap_or(f32::MAX)).ceil() as u32;
    window.set_size(PhysicalSize::new(w * 2, h * 2));
    play(window, keys);
    draw(window, w, h, out)
}

/// One picture of Ajustes.
struct SettingsShot {
    name: &'static str,
    tab: SettingsTab,
    /// The window's height cap (the screen's), None for none.
    cap: Option<f32>,
    /// "Limpiar residuos" pressed: its question shows.
    leftovers: bool,
    keys: &'static [Step],
}

fn settings_shots(window: &Rc<MinimalSoftwareWindow>, dir: &Path, dark: bool) -> Result<(), String> {
    let shot = |name, tab, cap| SettingsShot { name, tab, cap, leftovers: false, keys: &[] };
    let general = SettingsTab::General;
    let shots = [
        shot("settings", general, None),
        shot("settings-short", general, Some(480.0)),
        shot("settings-quality", SettingsTab::Quality, None),
        shot("settings-cookies", SettingsTab::Cookies, None),
        SettingsShot { leftovers: true, ..shot("settings-confirm", general, Some(560.0)) },
        SettingsShot {
            keys: &[Step::Key(TAB, 3), Step::Key(' ', 1), Step::Key(DOWN, 1)],
            ..shot("settings-keys", general, Some(480.0))
        },
        SettingsShot { keys: &[Step::Key(TAB, 9)], ..shot("settings-keys-scrolled", general, Some(480.0)) },
    ];
    for SettingsShot { name, tab, cap, leftovers, keys } in shots {
        let file = format!("{name}-{}.png", theme_name(dark));
        if !wanted(&file) {
            continue;
        }
        crate::look::set_english(dark);
        let fixture = Fixture { jobs: false, dark, ..Fixture::default() };
        let state = fixture_state(&Request::default(), &fixture);
        let remote = Remote::offline(&state, Request::default(), Box::new(move |op, _| setup_answer(op, leftovers)));
        let sites = vec![Site::INSTAGRAM, Site::YOUTUBE, Site::TIKTOK, Site::TWITCH];
        let s = Settings::new(&remote, sites, Rc::new(|| {})).map_err(|e| e.to_string())?;
        s.open();
        s.show_tab(Some(tab));
        // fit() sizes it by the General tab's height
        let press = || {
            if leftovers {
                s.ui.invoke_clean();
            }
        };
        draw_form(window, &s.ui, cap, press, keys, &dir.join(file))?;
        let _ = s.ui.hide();
        drop(s);
        settings::forget();
    }
    Ok(())
}

/// One picture of Acciones: its file name, what "inspect" answers, and what happens before it is drawn.
struct ActionsShot {
    name: &'static str,
    answer: Inspection,
    /// "Extraer" pressed first.
    extract: bool,
    /// "Borrar archivo" pressed first (its question shows).
    delete: bool,
    /// The download failed for want of a session (the "Problema" card).
    login: bool,
    keys: &'static [Step],
}

/// A downloaded Twitch video, and what "inspect" answers about it.
fn actions_shots(window: &Rc<MinimalSoftwareWindow>, dir: &Path, dark: bool) -> Result<(), String> {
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
    let shot = |name, answer| ActionsShot { name, answer, extract: false, delete: false, login: false, keys: &[] };
    let shots = [
        shot("actions", ins(true, 1080, 720)),
        ActionsShot { extract: true, ..shot("actions-same", ins(true, 720, 720)) },
        shot("actions-missing", ins(false, 1080, 720)),
        ActionsShot { delete: true, ..shot("actions-confirm", ins(true, 1080, 720)) },
        ActionsShot { keys: &[Step::Key(TAB, 3)], ..shot("actions-keys", ins(true, 1080, 720)) },
        ActionsShot { login: true, ..shot("actions-login", ins(false, 0, 720)) },
    ];
    for ActionsShot { name, answer, extract, delete, login, keys } in shots {
        let picture = format!("{name}-{}.png", theme_name(dark));
        if !wanted(&picture) {
            continue;
        }
        crate::look::set_english(dark);
        let mut j = job(
            Site::TWITCH,
            "twvod:2955796750",
            instatray_shared::time::now_ms(),
            Status::DONE,
            "New beta patch - fool and necrobinder changes",
        );
        j.files = vec![file.into()];
        if login {
            j.status = Status::FAILED;
            j.files.clear();
            j.message = Message::new(COOKIES_NEEDED).arg("Twitch").arg("Twitch");
        }
        let mut s =
            wire::read_state(&fixture_state(&Request::default(), &Fixture { jobs: false, dark, ..Fixture::default() }));
        s.jobs = vec![wire::job(&j)];
        s.finished = vec![j.id];
        let state = wire::state(&s);
        let (ins_reply, audio_reply) = (wire::inspection(&answer), wire::audio(&saved));
        let remote = Remote::offline(
            &state,
            Request::default(),
            Box::new(move |op, _| match op {
                Op::Inspect => Some(ins_reply.clone()),
                Op::ExtractAudio => Some(audio_reply.clone()),
                _ => None,
            }),
        );
        let a = Actions::new(&remote, j.id, Rc::new(|| {}), Rc::new(|_| {}))
            .map_err(|e| e.to_string())?
            .ok_or("the sample row is not in the state")?;
        a.open();
        let press = || {
            if extract {
                a.ui.invoke_extract();
            }
            if delete {
                a.ui.invoke_delete_file();
            }
        };
        draw_form(window, &a.ui, None, press, keys, &dir.join(picture))?;
        let _ = a.ui.hide();
        drop(a);
        actions::forget();
    }
    Ok(())
}
