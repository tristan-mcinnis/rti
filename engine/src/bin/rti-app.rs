//! RTI for Windows: a tray icon over the `rti` engine, the Windows twin of
//! `RTI v2.app`. Ctrl+Alt+Space asks, Ctrl+Alt+R shows research progress,
//! and meetings sync from Hex every ten minutes. Start and Stop meeting run
//! Hex's own `hex meetings record|stop`: Hex records, RTI never does. Plain Win32, no framework:
//! it calls `rti.exe` (installed beside it) for everything and keeps no
//! state of its own. Its own events go to the same log as the engine's.
#![cfg_attr(windows, windows_subsystem = "windows")]

#[path = "../paths.rs"]
#[allow(dead_code)]
mod paths;

#[cfg(not(windows))]
fn main() {
    eprintln!("rti-app is the Windows tray app; on macOS use RTI v2.app, elsewhere the rti command.");
    std::process::exit(1);
}

#[cfg(windows)]
fn main() {
    win::run();
}

#[cfg(windows)]
mod win {
    use super::paths;
    use std::os::windows::process::CommandExt;
    use std::path::PathBuf;
    use std::process::Command;
    use std::ptr::null;
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::Graphics::Gdi::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
    use windows_sys::Win32::UI::Shell::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    const WM_TRAY: u32 = WM_APP + 1;
    const WM_RESULT: u32 = WM_APP + 2;
    const ID_INPUT: usize = 10;
    const ID_ANSWER: usize = 11;
    const ID_DETAIL: usize = 12;
    const ID_RESEARCH_TEXT: usize = 13;
    const MENU_ASK: usize = 100;
    const MENU_RESEARCH: usize = 101;
    const MENU_SYNC: usize = 102;
    const MENU_LOG: usize = 103;
    const MENU_FOLDER: usize = 104;
    const MENU_QUIT: usize = 105;
    const MENU_START: usize = 106;
    const MENU_STOP: usize = 107;
    const HOTKEY_ASK: i32 = 1;
    const HOTKEY_RESEARCH: i32 = 2;
    const TIMER_SYNC: usize = 1;
    const TIMER_LIVE: usize = 2;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    /// What a worker thread hands back to the window thread.
    enum Done {
        Answer { turn: u32, question: String, json: Result<String, String>, refined: bool, started: std::time::Instant },
        Live(String),
        Sync(String),
        Hex(String),
    }

    struct Ui {
        recall: HWND,
        input: HWND,
        answer: HWND,
        detail: HWND,
        research: HWND,
        research_text: HWND,
        turn: u32,
        sync_state: String,
        /// The Ask box is asking for a meeting title instead of a question.
        naming_meeting: bool,
    }

    static mut UI: Ui = Ui {
        recall: std::ptr::null_mut(),
        input: std::ptr::null_mut(),
        answer: std::ptr::null_mut(),
        detail: std::ptr::null_mut(),
        research: std::ptr::null_mut(),
        research_text: std::ptr::null_mut(),
        turn: 0,
        sync_state: String::new(),
        naming_meeting: false,
    };

    fn ui() -> &'static mut Ui {
        // The UI is touched only on the window thread.
        unsafe { &mut *std::ptr::addr_of_mut!(UI) }
    }

    fn w(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn engine() -> PathBuf {
        static BIN: OnceLock<PathBuf> = OnceLock::new();
        BIN.get_or_init(|| {
            let beside = std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.join("rti.exe")));
            beside.filter(|p| p.exists()).unwrap_or_else(|| PathBuf::from("rti.exe"))
        })
        .clone()
    }

    fn root() -> PathBuf {
        std::env::var_os("RTI_ROOT").map(PathBuf::from).unwrap_or_else(paths::default_root)
    }

    /// Runs `rti.exe` with no console window.
    fn rti(args: &[&str]) -> Result<String, String> {
        let out = Command::new(engine()).arg("--root").arg(root()).args(args).creation_flags(CREATE_NO_WINDOW).output()
            .map_err(|e| format!("cannot run {}: {e}", engine().display()))?;
        if out.status.success() {
            Ok(String::from_utf8_lossy(&out.stdout).into_owned())
        } else {
            Err(String::from_utf8_lossy(&out.stderr).trim().to_string())
        }
    }

    fn post(done: Done) {
        let hwnd = ui().recall as usize;
        let ptr = Box::into_raw(Box::new(done)) as isize;
        unsafe { PostMessageW(hwnd as HWND, WM_RESULT, 0, ptr) };
    }

    fn set_text(hwnd: HWND, text: &str) {
        // Edit controls want CRLF line breaks.
        let text = text.replace("\r\n", "\n").replace('\n', "\r\n");
        unsafe { SetWindowTextW(hwnd, w(&text).as_ptr()) };
    }

    fn get_text(hwnd: HWND) -> String {
        let mut buf = vec![0u16; 2048];
        let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }

    /// Hex's command line: `hex.com` is its console front end on Windows
    /// (on PATH after Hex's installer); `hex.exe` is the app itself.
    fn hex(args: &[&str]) -> String {
        let local = std::env::var_os("LOCALAPPDATA").map(PathBuf::from).unwrap_or_default();
        let candidates = [PathBuf::from("hex.com"), local.join("Programs/hex/hex.com"), local.join("hex/hex.com"), PathBuf::from("hex.exe")];
        for bin in candidates {
            match Command::new(&bin).args(args).creation_flags(CREATE_NO_WINDOW).output() {
                Ok(out) => {
                    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
                    let text = text.trim();
                    return if out.status.success() {
                        format!("Hex: {}", if text.is_empty() { "done" } else { text })
                    } else {
                        format!("Hex said: {text}")
                    };
                }
                Err(_) => continue,
            }
        }
        "Hex was not found. Install Hex, or check that `hex` runs in a terminal.".into()
    }

    fn run_hex(args: Vec<String>) {
        paths::log(&format!("app hex {}", args.join(" ")));
        std::thread::spawn(move || {
            let refs: Vec<&str> = args.iter().map(String::as_str).collect();
            post(Done::Hex(hex(&refs)));
        });
    }

    /// Start meeting: the Ask box takes the title (the project's name in it
    /// is how RTI links the meeting), then Return starts Hex recording.
    fn name_meeting() {
        let u = ui();
        u.naming_meeting = true;
        set_text(u.input, "");
        set_text(u.answer, "Type the meeting title, with the project's name in it, and press Return to start recording in Hex.");
        set_text(u.detail, "");
        unsafe {
            if IsWindowVisible(u.recall) == 0 {
                toggle(u.recall, u.input);
            }
            SetFocus(u.input);
        }
    }

    fn ask(question: String, llm: bool, turn: u32, started: std::time::Instant) {
        std::thread::spawn(move || {
            let mut args = vec!["ask", question.as_str(), "--json"];
            if llm {
                args.push("--llm");
            }
            let json = rti(&args);
            post(Done::Answer { turn, question: question.clone(), json, refined: llm, started });
        });
    }

    fn submit() {
        let u = ui();
        let question = get_text(u.input).trim().to_string();
        if question.is_empty() {
            return;
        }
        if u.naming_meeting {
            u.naming_meeting = false;
            set_text(u.answer, "Starting the recording in Hex…");
            set_text(u.input, "");
            // Hex Meetings is off by default: turn it on first, so a start
            // never needs a terminal. It is idempotent when already on.
            paths::log("app hex settings set meetings.enabled true");
            std::thread::spawn(move || {
                let _ = hex(&["settings", "set", "meetings.enabled", "true"]);
                paths::log(&format!("app hex meetings record --title {question}"));
                post(Done::Hex(hex(&["meetings", "record", "--title", &question])));
            });
            return;
        }
        u.turn += 1;
        set_text(u.answer, "…");
        set_text(u.detail, "");
        ask(question, false, u.turn, std::time::Instant::now());
    }

    fn show_answer(turn: u32, question: String, json: Result<String, String>, refined: bool, started: std::time::Instant) {
        let u = ui();
        if turn != u.turn {
            return;
        }
        let v: serde_json::Value = match json.and_then(|j| serde_json::from_str(&j).map_err(|e| e.to_string())) {
            Ok(v) => v,
            Err(e) => {
                if !refined {
                    set_text(u.answer, &e);
                }
                return;
            }
        };
        let kind = v["kind"].as_str().unwrap_or("");
        set_text(u.answer, v["answer"].as_str().unwrap_or(""));
        let mut parts = vec![format!("{kind} · {} ms", started.elapsed().as_millis())];
        if let Some(p) = v["project"].as_str() {
            parts.push(p.to_string());
        }
        parts.extend(v["sources"].as_array().into_iter().flatten().take(3).filter_map(|s| s.as_str().map(String::from)));
        set_text(u.detail, &parts.join("  ·  "));
        // A passage answer shows the best line now and one model sentence
        // when it lands, as on the Mac.
        if kind == "passage" && !refined {
            ask(question, true, turn, started);
        }
    }

    fn toggle(hwnd: HWND, focus: HWND) {
        unsafe {
            if IsWindowVisible(hwnd) != 0 {
                ShowWindow(hwnd, SW_HIDE);
                return;
            }
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
            if !focus.is_null() {
                SetFocus(focus);
                SendMessageW(focus, 0x00B1 /* EM_SETSEL */, 0, -1);
            }
        }
    }

    /// Shows the window if hidden; never hides it.
    fn toggle_shown(hwnd: HWND, focus: HWND) {
        if unsafe { IsWindowVisible(hwnd) } == 0 {
            toggle(hwnd, focus);
        }
    }

    fn toggle_research() {
        let u = ui();
        let was_open = unsafe { IsWindowVisible(u.research) } != 0;
        toggle(u.research, std::ptr::null_mut());
        unsafe {
            if was_open {
                KillTimer(u.recall, TIMER_LIVE);
            } else {
                refresh_live();
                SetTimer(u.recall, TIMER_LIVE, 15_000, None);
            }
        }
    }

    fn refresh_live() {
        std::thread::spawn(|| post(Done::Live(rti(&["live"]).unwrap_or_else(|e| e))));
    }

    fn sync() {
        ui().sync_state = "Syncing…".into();
        std::thread::spawn(|| {
            let r = rti(&["sync"]).unwrap_or_else(|e| format!("Sync failed: {e}"));
            post(Done::Sync(r.lines().next().unwrap_or("").to_string()));
        });
    }

    fn open(path: &std::path::Path) {
        let _ = std::fs::create_dir_all(if path.is_dir() || path.extension().is_none() { path } else { path.parent().unwrap() });
        unsafe { ShellExecuteW(std::ptr::null_mut(), w("open").as_ptr(), w(&path.to_string_lossy()).as_ptr(), null(), null(), SW_SHOWNORMAL) };
    }

    fn tray_menu(hwnd: HWND) {
        unsafe {
            let menu = CreatePopupMenu();
            let add = |id: usize, text: &str| AppendMenuW(menu, MF_STRING, id, w(text).as_ptr());
            add(MENU_ASK, "Ask…\tCtrl+Alt+Space");
            add(MENU_RESEARCH, "Research view\tCtrl+Alt+R");
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            add(MENU_START, "Start meeting (Hex)…");
            add(MENU_STOP, "Stop meeting (Hex)");
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            add(MENU_SYNC, "Sync meetings now");
            AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, w(&ui().sync_state).as_ptr());
            add(MENU_FOLDER, "Open RTI folder");
            add(MENU_LOG, "Open log");
            AppendMenuW(menu, MF_SEPARATOR, 0, null());
            add(MENU_QUIT, "Quit");
            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            SetForegroundWindow(hwnd);
            TrackPopupMenu(menu, TPM_RIGHTBUTTON, pt.x, pt.y, 0, hwnd, null());
            DestroyMenu(menu);
        }
    }

    fn command(id: usize) {
        let u = ui();
        match id {
            MENU_ASK => toggle(u.recall, u.input),
            MENU_RESEARCH => toggle_research(),
            MENU_SYNC => sync(),
            MENU_LOG => open(&paths::log_file()),
            MENU_FOLDER => open(&root()),
            MENU_QUIT => unsafe { DestroyWindow(u.recall); },
            MENU_START => name_meeting(),
            MENU_STOP => {
                toggle_shown(u.recall, u.input);
                set_text(u.answer, "Stopping the recording; Hex transcribes it, then RTI syncs it.");
                run_hex(vec!["meetings".into(), "stop".into()]);
            }
            _ => {}
        }
    }

    unsafe extern "system" fn recall_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            WM_TRAY => {
                let event = (lp & 0xffff) as u32;
                if event == WM_LBUTTONUP {
                    toggle(ui().recall, ui().input);
                } else if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                    tray_menu(hwnd);
                }
                0
            }
            WM_HOTKEY => {
                match wp as i32 {
                    HOTKEY_ASK => toggle(ui().recall, ui().input),
                    HOTKEY_RESEARCH => toggle_research(),
                    _ => {}
                }
                0
            }
            WM_COMMAND => {
                let id = wp & 0xffff;
                match id as i32 {
                    IDOK => submit(),
                    IDCANCEL => {
                        ui().naming_meeting = false;
                        ShowWindow(hwnd, SW_HIDE);
                    }
                    _ => command(id),
                }
                0
            }
            WM_TIMER => {
                match wp {
                    TIMER_SYNC => {
                        sync();
                        SetTimer(hwnd, TIMER_SYNC, 600_000, None);
                    }
                    TIMER_LIVE => refresh_live(),
                    _ => {}
                }
                0
            }
            WM_RESULT => {
                let done = Box::from_raw(lp as *mut Done);
                match *done {
                    Done::Answer { turn, question, json, refined, started } => show_answer(turn, question, json, refined, started),
                    Done::Live(text) => set_text(ui().research_text, &text),
                    Done::Hex(text) => {
                        paths::log(&format!("app {text}"));
                        set_text(ui().answer, &text);
                        // A stopped meeting is ready to import once Hex
                        // finishes transcribing; sync again in a minute.
                        SetTimer(hwnd, TIMER_SYNC, 60_000, None);
                    }
                    Done::Sync(line) => {
                        paths::log(&format!("app sync: {line}"));
                        ui().sync_state = line;
                    }
                }
                0
            }
            WM_CLOSE => {
                ShowWindow(hwnd, SW_HIDE);
                0
            }
            WM_DESTROY => {
                let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
                nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
                nid.hWnd = hwnd;
                nid.uID = 1;
                Shell_NotifyIconW(NIM_DELETE, &nid);
                paths::log("app quit");
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }

    unsafe extern "system" fn research_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        match msg {
            WM_SIZE => {
                let (cw, ch) = ((lp & 0xffff) as i32, ((lp >> 16) & 0xffff) as i32);
                MoveWindow(ui().research_text, 0, 0, cw, ch, 1);
                0
            }
            WM_CLOSE => {
                ShowWindow(hwnd, SW_HIDE);
                KillTimer(ui().recall, TIMER_LIVE);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wp, lp),
        }
    }

    unsafe fn child(class: &str, text: &str, style: u32, x: i32, y: i32, cw: i32, ch: i32, parent: HWND, id: usize, font: HFONT) -> HWND {
        let h = CreateWindowExW(0, w(class).as_ptr(), w(text).as_ptr(), WS_CHILD | WS_VISIBLE | style, x, y, cw, ch, parent, id as HMENU,
            GetModuleHandleW(null()), null());
        SendMessageW(h, WM_SETFONT, font as usize, 1);
        h
    }

    unsafe fn font(height: i32, face: &str) -> HFONT {
        CreateFontW(-height, 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, w(face).as_ptr())
    }

    pub fn run() {
        // One copy at a time: a second launch just quits.
        unsafe {
            let class = w("RTIRecall");
            if !FindWindowW(class.as_ptr(), null()).is_null() {
                return;
            }
            let instance = GetModuleHandleW(null());
            let icon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(recall_proc);
            wc.hInstance = instance;
            wc.lpszClassName = class.as_ptr();
            wc.hIcon = icon;
            wc.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
            wc.hbrBackground = (COLOR_WINDOW + 1) as HBRUSH;
            RegisterClassW(&wc);
            let research_class = w("RTIResearch");
            wc.lpfnWndProc = Some(research_proc);
            wc.lpszClassName = research_class.as_ptr();
            RegisterClassW(&wc);

            let (sw, sh) = (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN));
            let recall = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class.as_ptr(), w("RTI · Ask").as_ptr(),
                WS_POPUP | WS_CAPTION | WS_SYSMENU, (sw - 660) / 2, sh / 4, 660, 190, std::ptr::null_mut(), std::ptr::null_mut(), instance, null());
            let (big, body, small) = (font(22, "Segoe UI"), font(17, "Segoe UI"), font(13, "Segoe UI"));
            let u = ui();
            u.recall = recall;
            u.input = child("EDIT", "", WS_TABSTOP | ES_AUTOHSCROLL as u32, 16, 12, 612, 32, recall, ID_INPUT, big);
            u.answer = child("EDIT", "", ES_MULTILINE as u32 | ES_READONLY as u32, 16, 54, 612, 60, recall, ID_ANSWER, body);
            u.detail = child("EDIT", "", ES_READONLY as u32 | ES_AUTOHSCROLL as u32, 16, 120, 612, 20, recall, ID_DETAIL, small);
            // Hidden default button: Return submits, Esc hides (via IsDialogMessage).
            child("BUTTON", "Ask", BS_DEFPUSHBUTTON as u32, -100, -100, 10, 10, recall, IDOK as usize, small);
            SendMessageW(u.input, 0x1501 /* EM_SETCUEBANNER */, 1, w("Ask about a project: how many cities in this study?").as_ptr() as isize);

            u.research = CreateWindowExW(0, research_class.as_ptr(), w("RTI · Research").as_ptr(), WS_OVERLAPPEDWINDOW,
                sw - 620, 80, 580, 700, std::ptr::null_mut(), std::ptr::null_mut(), instance, null());
            u.research_text = child("EDIT", "", WS_VSCROLL | ES_MULTILINE as u32 | ES_READONLY as u32, 0, 0, 560, 660, u.research,
                ID_RESEARCH_TEXT, font(15, "Consolas"));

            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = recall;
            nid.uID = 1;
            nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
            nid.uCallbackMessage = WM_TRAY;
            nid.hIcon = icon;
            for (i, c) in "RTI".encode_utf16().enumerate() {
                nid.szTip[i] = c;
            }
            Shell_NotifyIconW(NIM_ADD, &nid);

            let mods = MOD_CONTROL | MOD_ALT | MOD_NOREPEAT;
            let ask_ok = RegisterHotKey(recall, HOTKEY_ASK, mods, VK_SPACE as u32) != 0;
            let research_ok = RegisterHotKey(recall, HOTKEY_RESEARCH, mods, 'R' as u32) != 0;
            paths::log(&format!("app start: root {}, engine {}, hotkeys ask {ask_ok} research {research_ok}", root().display(), engine().display()));

            sync();
            SetTimer(recall, TIMER_SYNC, 600_000, None);
            if let Ok(q) = std::env::var("RTI_SMOKE_QUESTION") {
                // CI smoke test: open both windows and ask.
                toggle(recall, u.input);
                set_text(u.input, &q);
                submit();
                toggle_research();
            }

            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                if IsDialogMessageW(recall, &msg) != 0 {
                    continue;
                }
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
