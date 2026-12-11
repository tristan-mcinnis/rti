//! RTI for Windows: a tray icon and one window over the `rti` engine, drawn
//! with Rune in Hex's own style (sidebar, list and detail, live transcript).
//! Ctrl+Alt+Space opens Ask, Ctrl+Alt+R opens Research. Start and Stop
//! recording run Hex's `hex meetings record|stop`: Hex records, RTI never
//! does. Everything else runs `rti.exe` (installed beside this app), which
//! logs every command to the one log file.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[path = "../../src/paths.rs"]
#[allow(dead_code)]
mod paths;
mod style;
mod view;

use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use rune::{App, AppHandle, AppSpec, KeyEvent, TextEdit, Tray, TrayEvent, TrayIcon, TrayItem, TraySpec, Tx};
use serde::Deserialize;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

// --- What the engine reports -------------------------------------------------

#[derive(Deserialize, Default, Clone, Debug)]
pub struct Status {
    pub recording: Option<Live>,
    #[serde(default)]
    pub projects: Vec<Project>,
    #[serde(default)]
    pub meetings: Vec<MeetingRow>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct ProjectRef {
    pub id: String,
    pub name: String,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Project {
    pub id: String,
    pub name: String,
    pub client: String,
    pub guide: bool,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Live {
    pub source_id: String,
    pub id: String,
    pub title: String,
    pub status: String,
    pub elapsed_ms: i64,
    pub lines: Vec<(i64, String, String)>,
    pub project: Option<ProjectRef>,
    pub project_how: String,
    pub guide: bool,
    pub progress: Option<Progress>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct MeetingRow {
    pub id: String,
    pub title: String,
    pub started: String,
    pub kind: String,
    pub duration_min: Option<i64>,
    pub project: Option<ProjectRef>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Shown {
    pub id: String,
    pub title: String,
    pub started: String,
    pub kind: String,
    pub duration_min: Option<i64>,
    pub project: Option<ProjectRef>,
    pub lines: Vec<(i64, String, String)>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Progress {
    pub elapsed: String,
    pub current: Option<String>,
    pub current_text: Option<String>,
    pub questions: Vec<Question>,
    pub sections: Vec<Section>,
    pub go_back_to: Vec<String>,
    pub tallies: Vec<Tally>,
    pub frequent_terms: Vec<(String, usize)>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Question {
    pub qid: String,
    pub section: String,
    pub text: String,
    pub status: String,
    pub answers: usize,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Section {
    pub id: String,
    pub budget_min: Option<i64>,
    pub ran_min: f64,
    pub over: bool,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Tally {
    pub qid: Option<String>,
    pub at: String,
    pub votes: Vec<(String, u32)>,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Answer {
    pub answer: String,
    pub kind: String,
    pub project: Option<String>,
    pub sources: Vec<String>,
}

// --- Window state ---------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Pane {
    #[default]
    Ask,
    Meetings,
    Research,
}

/// What the Meetings detail shows.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Selected {
    Live,
    Meeting(String),
    /// The Start recording form.
    New,
}

pub struct Rti {
    pub pane: Pane,
    pub handle: Option<AppHandle<Rti>>,
    pub status: Status,
    /// The engine could not answer (`rti.exe` missing, a broken folder).
    pub error: Option<String>,
    pub sync_line: String,
    // Ask
    pub question: TextEdit,
    pub asked: String,
    pub answer: Option<Answer>,
    pub answer_ms: u128,
    pub answer_error: Option<String>,
    pub asking: bool,
    pub turn: u32,
    // Meetings
    pub search: TextEdit,
    pub selected: Option<Selected>,
    pub shown: Option<Shown>,
    pub new_title: TextEdit,
    pub new_project: Option<String>,
    pub hex_busy: Option<&'static str>,
    pub hex_note: Option<String>,
    /// Link the next recording that appears to this project.
    pub pending_link: Option<String>,
    pub copied: Option<String>,
    // Research
    pub linking: Option<String>,
    pub picking: bool,
}

fn init() -> Rti {
    Rti {
        pane: Pane::Meetings,
        handle: None,
        status: Status::default(),
        error: None,
        sync_line: String::new(),
        question: TextEdit::new(""),
        asked: String::new(),
        answer: None,
        answer_ms: 0,
        answer_error: None,
        asking: false,
        turn: 0,
        search: TextEdit::new(""),
        selected: None,
        shown: None,
        new_title: TextEdit::new(""),
        new_project: None,
        hex_busy: None,
        hex_note: None,
        pending_link: None,
        copied: None,
        linking: None,
        picking: false,
    }
}

// --- The engine and Hex ------------------------------------------------------------

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

fn quiet(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

fn engine() -> PathBuf {
    static BIN: OnceLock<PathBuf> = OnceLock::new();
    BIN.get_or_init(|| {
        let name = if cfg!(windows) { "rti.exe" } else { "rti" };
        let beside = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join(name)));
        beside.filter(|p| p.exists()).unwrap_or_else(|| PathBuf::from(name))
    })
    .clone()
}

pub fn root() -> PathBuf {
    std::env::var_os("RTI_ROOT").map(PathBuf::from).unwrap_or_else(paths::default_root)
}

/// Runs `rti` with no console window.
fn rti(args: &[&str]) -> Result<String, String> {
    let out = quiet(Command::new(engine()).arg("--root").arg(root()).args(args))
        .output()
        .map_err(|e| format!("RTI's engine ({}) could not start: {e}", engine().display()))?;
    if out.status.success() {
        Ok(String::from_utf8_lossy(&out.stdout).into_owned())
    } else {
        Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
    }
}

/// Hex's command line. Hex 3.x on Windows installs per version under
/// `%APPDATA%\hex\versions\<version>\hex.exe` (what its Copy to Agent
/// prompt runs); older installs put `hex.com` on PATH.
fn hex_bin() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("RTI_HEX") {
        return Some(PathBuf::from(p));
    }
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from).unwrap_or_default();
    let mut versions: Vec<PathBuf> = std::fs::read_dir(env("APPDATA").join("hex").join("versions"))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path().join(if cfg!(windows) { "hex.exe" } else { "hex" }))
        .filter(|p| p.is_file())
        .collect();
    versions.sort_by_key(|p| p.parent().and_then(|d| d.file_name()).map(|n| version_key(&n.to_string_lossy())));
    let mut candidates: Vec<PathBuf> = versions.into_iter().rev().collect();
    candidates.extend([
        env("LOCALAPPDATA").join("Programs/hex/hex.com"),
        env("LOCALAPPDATA").join("hex/hex.com"),
        PathBuf::from("hex.com"),
        PathBuf::from("hex.exe"),
        PathBuf::from("hex"),
    ]);
    candidates.into_iter().find(|c| c.is_file() || quiet(Command::new(c).arg("--version")).output().is_ok())
}

fn version_key(v: &str) -> Vec<u32> {
    v.split('.').map(|x| x.parse().unwrap_or(0)).collect()
}

fn hex(args: &[&str]) -> Result<String, String> {
    let bin = hex_bin().ok_or("Hex was not found. Install Hex 3.7 or later, then try again.")?;
    paths::log(&format!("app hex {}", args.join(" ")));
    let out = quiet(Command::new(&bin).args(args)).output().map_err(|e| format!("Hex could not start: {e}"))?;
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr)).trim().to_string();
    paths::log(&format!("app hex said: {said}"));
    if out.status.success() { Ok(said) } else { Err(if said.is_empty() { "Hex refused.".into() } else { said }) }
}

/// Runs `work` off the window thread, then `done` on it.
fn background<T: Send + 'static>(s: &Rti, name: &'static str, work: impl FnOnce() -> T + Send + 'static, done: impl FnOnce(&mut Rti, T, &mut Tx) + Send + 'static) {
    let Some(handle) = s.handle.clone() else { return };
    let _ = rune::task::spawn(name, move || {
        let out = work();
        handle.update(move |s, tx| done(s, out, tx));
    });
}

pub fn refresh(s: &Rti) {
    background(s, "rti status", || rti(&["status", "--json"]), |s, out, _| apply_status(s, out));
}

fn apply_status(s: &mut Rti, out: Result<String, String>) {
    match out.and_then(|t| serde_json::from_str::<Status>(&t).map_err(|e| e.to_string())) {
        Ok(status) => {
            s.error = None;
            let was_live = s.status.recording.is_some();
            s.status = status;
            match (&s.status.recording, &s.selected) {
                (Some(_), None) if !was_live => s.selected = Some(Selected::Live),
                (None, Some(Selected::Live)) => s.selected = None,
                _ => {}
            }
            if let (Some(live), Some(project)) = (&s.status.recording, s.pending_link.take()) {
                let source = live.source_id.clone();
                link(s, source, project);
            }
            if s.status.recording.is_some() {
                s.hex_busy = s.hex_busy.filter(|b| *b != "Starting…");
            } else {
                s.hex_busy = s.hex_busy.filter(|b| *b != "Finalizing…");
            }
        }
        Err(e) => s.error = Some(e),
    }
}

pub fn link(s: &mut Rti, source: String, project: String) {
    s.linking = Some(project.clone());
    background(s, "rti link", move || rti(&["link", &source, &project]), |s, out, _| {
        s.linking = None;
        s.picking = false;
        if let Err(e) = out {
            s.error = Some(e);
        }
        refresh(s);
    });
}

pub fn sync(s: &mut Rti) {
    s.sync_line = "Syncing…".into();
    background(s, "rti sync", || rti(&["sync"]), |s, out, _| {
        s.sync_line = match out {
            Ok(text) => text.lines().next().unwrap_or("").to_string(),
            Err(e) => format!("Sync failed: {e}"),
        };
        paths::log(&format!("app sync: {}", s.sync_line));
        refresh(s);
    });
}

pub fn ask(s: &mut Rti) {
    let q = s.question.text.trim().to_string();
    if q.is_empty() {
        return;
    }
    s.turn += 1;
    s.asking = true;
    s.asked = q.clone();
    s.answer_error = None;
    ask_turn(s, q, false, s.turn, std::time::Instant::now());
}

fn ask_turn(s: &Rti, q: String, llm: bool, turn: u32, started: std::time::Instant) {
    background(
        s,
        "rti ask",
        move || {
            let mut args = vec!["ask", q.as_str(), "--json"];
            if llm {
                args.push("--llm");
            }
            (q.clone(), rti(&args))
        },
        move |s, (q, out), _| {
            if turn != s.turn {
                return;
            }
            s.asking = false;
            match out.and_then(|t| serde_json::from_str::<Answer>(&t).map_err(|e| e.to_string())) {
                Ok(a) => {
                    let passage = a.kind == "passage" && !llm;
                    s.answer = Some(a);
                    s.answer_ms = started.elapsed().as_millis();
                    // A passage answer shows the best line now and one model
                    // sentence when it lands.
                    if passage {
                        ask_turn(s, q, true, turn, started);
                    }
                }
                Err(e) if !llm => {
                    s.answer = None;
                    s.answer_error = Some(e);
                }
                Err(_) => {}
            }
        },
    );
}

pub fn show(s: &mut Rti, id: String) {
    s.selected = Some(Selected::Meeting(id.clone()));
    if s.shown.as_ref().is_some_and(|m| m.id == id) {
        return;
    }
    s.shown = None;
    background(s, "rti show", move || rti(&["show", &id, "--json"]), |s, out, _| match out.and_then(|t| serde_json::from_str::<Shown>(&t).map_err(|e| e.to_string())) {
        Ok(m) if s.selected == Some(Selected::Meeting(m.id.clone())) => s.shown = Some(m),
        Ok(_) => {}
        Err(e) => s.error = Some(e),
    });
}

/// Start recording in Hex: turn Meetings on, record with the title, and link
/// the recording to the chosen project once it shows up.
pub fn start_recording(s: &mut Rti) {
    let title = s.new_title.text.trim().to_string();
    s.pending_link = s.new_project.clone();
    s.hex_busy = Some("Starting…");
    s.hex_note = None;
    s.selected = Some(Selected::Live);
    background(
        s,
        "hex record",
        move || {
            // Hex Meetings is off by default: turn it on first, so a start
            // never needs a terminal. It is idempotent when already on.
            let _ = hex(&["settings", "set", "meetings.enabled", "true"]);
            let mut args = vec!["meetings", "record"];
            if !title.is_empty() {
                args.extend(["--title", title.as_str()]);
            }
            hex(&args)
        },
        |s, out, _| {
            if let Err(e) = out {
                s.hex_busy = None;
                s.pending_link = None;
                s.hex_note = Some(e);
                s.selected = Some(Selected::New);
            }
            refresh(s);
        },
    );
}

pub fn stop_recording(s: &mut Rti) {
    s.hex_busy = Some("Finalizing…");
    background(s, "hex stop", || hex(&["meetings", "stop"]), |s, out, _| {
        if let Err(e) = out {
            s.hex_busy = None;
            s.hex_note = Some(e);
        }
        refresh(s);
        // Hex transcribes, then the next sync imports it.
        let handle = s.handle.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_secs(60));
            if let Some(h) = handle {
                h.update(|s, _| sync(s));
            }
        });
    });
}

pub fn open_path(path: PathBuf, tx: &mut Tx) {
    let _ = std::fs::create_dir_all(if path.extension().is_none() { &path } else { path.parent().unwrap_or(&path) });
    let _ = tx.open_path(&path);
}

// --- Window plumbing ---------------------------------------------------------------

fn on_key(s: &mut Rti, ev: &KeyEvent, tx: &mut Tx) -> bool {
    match ev.key {
        rune::Key::Escape => {
            if s.selected == Some(Selected::New) {
                s.selected = None;
            } else if s.picking {
                s.picking = false;
            } else {
                tx.close_window();
            }
            true
        }
        _ => false,
    }
}

pub fn go(s: &mut Rti, pane: Pane, tx: &mut Tx) {
    s.pane = pane;
    if pane == Pane::Ask {
        tx.focus_when_shown("ask-field", false);
    }
    refresh(s);
}

fn open_on(s: &mut Rti, pane: Pane, tx: &mut Tx) {
    go(s, pane, tx);
    if let Some(h) = &s.handle {
        h.open();
        h.focus();
    }
}

fn hotkey_ask(s: &mut Rti, tx: &mut Tx) {
    open_on(s, Pane::Ask, tx);
}

fn hotkey_research(s: &mut Rti, tx: &mut Tx) {
    open_on(s, Pane::Research, tx);
}

/// The tray's icon: Hex-like ink square with a dot, red while recording.
fn tray_icon(recording: bool) -> TrayIcon {
    const N: u32 = 32;
    let mut px = vec![0u8; (N * N * 4) as usize];
    let dot = if recording { [220, 60, 60] } else { [250, 250, 250] };
    for y in 0..N {
        for x in 0..N {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            // Rounded square, radius 8.
            let (cx, cy) = (fx.clamp(8.0, 24.0), fy.clamp(8.0, 24.0));
            let inside = ((fx - cx).powi(2) + (fy - cy).powi(2)).sqrt() <= 8.0 && fx > 1.0 && fy > 1.0 && fx < 31.0 && fy < 31.0;
            let d = ((fx - 16.0).powi(2) + (fy - 16.0).powi(2)).sqrt();
            let i = ((y * N + x) * 4) as usize;
            if d <= 6.5 {
                px[i..i + 4].copy_from_slice(&[dot[0], dot[1], dot[2], 255]);
            } else if inside {
                px[i..i + 4].copy_from_slice(&[32, 32, 32, 255]);
            }
        }
    }
    TrayIcon::rgba(N, N, px)
}

fn tray_menu(recording: bool) -> Vec<TrayItem> {
    vec![
        TrayItem::action("open", "Open RTI"),
        TrayItem::action("ask", "Ask…\tCtrl+Alt+Space"),
        TrayItem::action("research", "Research\tCtrl+Alt+R"),
        TrayItem::Separator,
        if recording { TrayItem::action("stop", "Stop & transcribe") } else { TrayItem::action("start", "Start recording…") },
        TrayItem::action("sync", "Sync meetings now"),
        TrayItem::action("folder", "Open RTI folder"),
        TrayItem::action("log", "Open log"),
        TrayItem::Separator,
        TrayItem::action("quit", "Quit RTI"),
    ]
}

#[cfg(windows)]
mod caption {
    //! Blends the native title bar into the window, as Hex does: DWM paints
    //! the caption the window's background colour.
    use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};

    static HWND: AtomicIsize = AtomicIsize::new(0);
    static LAST: AtomicU32 = AtomicU32::new(u32::MAX);

    pub fn remember(hwnd: isize) {
        HWND.store(hwnd, Ordering::Relaxed);
        LAST.store(u32::MAX, Ordering::Relaxed);
    }

    pub fn match_title_bar(background: rune::Color, dark: bool) {
        let [r, g, b, _] = background.premul_srgb(1.0);
        let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u32;
        let color = byte(r) | byte(g) << 8 | byte(b) << 16;
        let key = color | (dark as u32) << 24;
        let hwnd = HWND.load(Ordering::Relaxed);
        if hwnd == 0 || LAST.swap(key, Ordering::Relaxed) == key {
            return;
        }
        let dark = i32::from(dark);
        unsafe {
            DwmSetWindowAttribute(hwnd as _, DWMWA_USE_IMMERSIVE_DARK_MODE as u32, (&raw const dark).cast(), 4);
            DwmSetWindowAttribute(hwnd as _, DWMWA_CAPTION_COLOR as u32, (&raw const color).cast(), 4);
        }
    }
}

#[cfg(not(windows))]
mod caption {
    pub fn match_title_bar(_: rune::Color, _: bool) {}
}

pub use caption::match_title_bar;

fn main() {
    let mut app = App::new(AppSpec::<Rti> {
        min_size: Some((860.0, 560.0)),
        scenes: view::SCENES,
        fonts: rune_theme_opencode::FONTS,
        families: rune_theme_opencode::FAMILIES,
        on_key: Some(on_key),
        ..AppSpec::new("RTI", (980.0, 760.0), init, view::view)
    })
    .keep_running()
    .global_shortcut("ctrl+alt+space", hotkey_ask)
    .global_shortcut("ctrl+alt+r", hotkey_research);
    #[cfg(windows)]
    {
        app = app.on_window(|window| {
            use rune::raw_window_handle::RawWindowHandle;
            let _ = window.with_raw_handle(|h| {
                if let RawWindowHandle::Win32(w) = h.as_raw() {
                    caption::remember(w.hwnd.get());
                }
            });
        });
    }
    if rune::is_headless() {
        app.run();
        return;
    }
    let smoke = std::env::var("RTI_SMOKE_QUESTION").ok();
    if smoke.is_none() && !std::env::args().any(|a| a == "--open") {
        app = app.windowless();
    }
    let handle = app.handle();
    handle.update({
        let h = handle.clone();
        move |s, _| {
            s.handle = Some(h);
            refresh(s);
            sync(s);
        }
    });

    // The tray: its own thread on Windows; picks come back as updates.
    let tray: Arc<Mutex<Option<Tray>>> = Arc::new(Mutex::new(None));
    let tray_app = handle.clone();
    let spec = TraySpec::new("rti", "RTI", tray_icon(false)).tooltip("RTI").menu(tray_menu(false));
    match Tray::new(spec, move |event| match event {
        TrayEvent::Activate { .. } => tray_app.update(|s, tx| open_on(s, s.pane, tx)),
        TrayEvent::Menu(id) => tray_app.update(move |s, tx| match id.as_str() {
            "open" => open_on(s, s.pane, tx),
            "ask" => open_on(s, Pane::Ask, tx),
            "research" => open_on(s, Pane::Research, tx),
            "start" => {
                s.selected = Some(Selected::New);
                open_on(s, Pane::Meetings, tx);
            }
            "stop" => stop_recording(s),
            "sync" => sync(s),
            "folder" => open_path(root(), tx),
            "log" => open_path(paths::log_file(), tx),
            "quit" => tx.quit(),
            _ => {}
        }),
        _ => {}
    }) {
        Ok(t) => *tray.lock().unwrap() = Some(t),
        Err(e) => paths::log(&format!("app tray unavailable: {e}")),
    }

    // Hotkeys register once the loop runs; report how it went, then keep the
    // live view fresh: every 2 s while the window shows or a meeting records,
    // every 30 s otherwise, and sync every 10 minutes.
    let watcher = handle.clone();
    let tray_watch = tray.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(1500));
        let errors = watcher.take_shortcut_errors();
        let failed = |chord: &str| errors.iter().any(|e| format!("{e:?}").to_lowercase().contains(chord));
        paths::log(&format!(
            "app start {VERSION}: root {}, engine {}, hex {}, hotkeys ask {} research {}",
            root().display(),
            engine().display(),
            hex_bin().map(|p| p.display().to_string()).unwrap_or("not found".into()),
            !failed("space"),
            !failed("ctrl+alt+r") && !failed("key r") && !failed("keyr"),
        ));
        for e in &errors {
            paths::log(&format!("app hotkey error: {e:?}"));
        }
        if let Some(q) = smoke {
            watcher.update(move |s, tx| {
                open_on(s, Pane::Ask, tx);
                s.question = TextEdit::new(&q);
                ask(s);
            });
        }
        let live = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut tick: u64 = 0;
        loop {
            std::thread::sleep(Duration::from_secs(2));
            tick += 1;
            if tick % 300 == 0 {
                watcher.update(|s, _| sync(s));
            }
            let recording = live.load(std::sync::atomic::Ordering::Relaxed);
            if watcher.is_visible() || recording || tick % 15 == 0 {
                let out = rti(&["status", "--json"]);
                let now_live = out.as_ref().ok().and_then(|t| serde_json::from_str::<Status>(t).ok()).is_some_and(|s| s.recording.is_some());
                if now_live != recording {
                    live.store(now_live, std::sync::atomic::Ordering::Relaxed);
                    if let Some(t) = tray_watch.lock().unwrap().as_ref() {
                        let _ = t.set_icon(tray_icon(now_live));
                        t.set_menu(tray_menu(now_live));
                        t.set_tooltip(if now_live { "RTI · recording in Hex" } else { "RTI" });
                    }
                }
                watcher.update(move |s, _| apply_status(s, out));
            }
        }
    });
    app.run();
}
