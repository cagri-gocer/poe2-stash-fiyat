//! Tıklamaları oyuna geçiren şeffaf üst pencere, kısayollar ve oyun penceresi takibi.

use crate::layout::Screen;
use anyhow::{bail, Result};
use std::cell::RefCell;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};
use std::sync::{Mutex, Once};
use tiny_skia::Pixmap;
use windows_sys::w;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::Console::{AttachConsole, ATTACH_PARENT_PROCESS};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Registry::*;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::System::Threading::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::{FOLDERID_Documents, SHGetKnownFolderPath, ShellExecuteW};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub struct Overlay {
    hwnd: HWND,
    shown: bool,
}

pub enum Event {
    Tick,
    Hotkey(usize),
    /// The mouse did something over one of the panels.
    Panel,
}

/// The mouse over a panel, in the panel's own pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PanelEvent {
    Move(i32, i32),
    /// The left button and whether it went down.
    Button(i32, i32, bool),
    /// Notches, upwards positive.
    Wheel(f32),
    /// A letter typed while the panel has the keyboard.
    Char(char),
    /// A virtual key and whether Ctrl and Shift were held.
    Key(u16, bool, bool),
}

thread_local! {
    /// All panels live on the thread of the game loop.
    static PANEL_EVENTS: RefCell<Vec<(isize, PanelEvent)>> = const { RefCell::new(vec![]) };
}

/// Takes what happened over one panel since the last call.
pub fn take_panel_events(panel: isize) -> Vec<PanelEvent> {
    PANEL_EVENTS.with_borrow_mut(|all| {
        let (mine, rest) = all.drain(..).partition(|e| e.0 == panel);
        *all = rest;
        let mine: Vec<(isize, PanelEvent)> = mine;
        mine.into_iter().map(|e| e.1).collect()
    })
}

/// Must run before any window or coordinate call so sizes are real pixels.
pub fn use_real_pixels() {
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
}

/// "End task" and the like may address an overlay; closing just that would leave the program
/// running without it, so the window is closed instead.
unsafe extern "system" fn overlay_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if msg == WM_CLOSE {
        PostMessageW(FindWindowW(w!("StashFiyatPencere"), null()), WM_CLOSE, 0, 0);
        return 0;
    }
    DefWindowProcW(h, msg, wp, lp)
}

unsafe extern "system" fn panel_proc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let at = ((lp & 0xffff) as i16 as i32, (lp >> 16 & 0xffff) as i16 as i32);
    let e = match msg {
        // The game keeps the keyboard while its panels are pressed.
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_MOUSEMOVE => PanelEvent::Move(at.0, at.1),
        WM_LBUTTONDOWN => {
            SetCapture(h);
            PanelEvent::Button(at.0, at.1, true)
        }
        WM_LBUTTONUP => {
            ReleaseCapture();
            PanelEvent::Button(at.0, at.1, false)
        }
        WM_MOUSEWHEEL => PanelEvent::Wheel((wp >> 16 & 0xffff) as i16 as f32 / 120.0),
        WM_CHAR => match char::from_u32(wp as u32).filter(|c| !c.is_control()) {
            Some(c) => PanelEvent::Char(c),
            None => return 0,
        },
        WM_KEYDOWN => PanelEvent::Key(wp as u16, down(VK_CONTROL), down(VK_SHIFT)),
        _ => return overlay_proc(h, msg, wp, lp),
    };
    PANEL_EVENTS.with_borrow_mut(|all| {
        // Only the last of many moves matters.
        if let (PanelEvent::Move(..), Some((w, PanelEvent::Move(..)))) = (e, all.last()) {
            if *w == h as isize {
                all.pop();
            }
        }
        all.push((h as isize, e));
    });
    0
}

impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe { DestroyWindow(self.hwnd) };
    }
}

impl Overlay {
    /// Only one overlay needs to `tick`; the message loop is shared.
    pub fn new(tick: bool) -> Result<Overlay> {
        let o = Overlay::create(w!("StashFiyatKatmani"), overlay_proc, WS_EX_TRANSPARENT)?;
        if tick {
            unsafe { SetTimer(o.hwnd, 1, 40, None) };
        }
        Ok(o)
    }

    /// A window over the game that takes the mouse but never the keyboard.
    pub fn panel() -> Result<Overlay> {
        Overlay::create(w!("StashFiyatPanel"), panel_proc, 0)
    }

    fn create(class: *const u16, proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT, extra: WINDOW_EX_STYLE) -> Result<Overlay> {
        unsafe {
            let inst = GetModuleHandleW(null());
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(proc);
            wc.hCursor = LoadCursorW(null_mut(), IDC_ARROW);
            wc.hInstance = inst;
            wc.lpszClassName = class;
            RegisterClassW(&wc);
            let hwnd = CreateWindowExW(
                WS_EX_LAYERED | extra | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class,
                w!("PoE 2 Hermes"),
                WS_POPUP,
                0,
                0,
                1,
                1,
                null_mut(),
                null_mut(),
                inst,
                null(),
            );
            if hwnd.is_null() {
                bail!(tf!("katman penceresi açılamadı ({})", "the overlay window could not be opened ({})", GetLastError()));
            }
            Ok(Overlay { hwnd, shown: false })
        }
    }

    pub fn id(&self) -> isize {
        self.hwnd as isize
    }

    /// Milliseconds between ticks of the window that ticks.
    pub fn pace(&self, ms: u32) {
        unsafe { SetTimer(self.hwnd, 1, ms, None) };
    }

    /// Lets clicks through to what is behind, or takes them.
    pub fn set_through(&self, on: bool) {
        unsafe {
            let old = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let bit = WS_EX_TRANSPARENT as isize;
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, if on { old | bit } else { old & !bit });
        }
    }

    /// Gives the panel the keyboard, for typing into it.
    pub fn take_keys(&self) {
        unsafe { SetForegroundWindow(self.hwnd) };
    }

    /// Whether what is typed goes to this window.
    pub fn has_keys(&self) -> bool {
        unsafe { GetForegroundWindow() == self.hwnd }
    }

    /// Blocks for the next timer tick or hotkey; `None` on quit.
    pub fn next(&self) -> Option<Event> {
        unsafe {
            let mut m: MSG = std::mem::zeroed();
            while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
                match m.message {
                    WM_TIMER => return Some(Event::Tick),
                    WM_HOTKEY => return Some(Event::Hotkey(m.wParam)),
                    _ => {
                        TranslateMessage(&m);
                        DispatchMessageW(&m);
                        if PANEL_EVENTS.with_borrow(|e| !e.is_empty()) {
                            return Some(Event::Panel);
                        }
                    }
                }
            }
            None
        }
    }

    pub fn hide(&mut self) {
        if self.shown {
            unsafe { ShowWindow(self.hwnd, SW_HIDE) };
            self.shown = false;
        }
    }

    /// Shows the image at the given position with an overall opacity.
    pub fn show(&mut self, pm: &Pixmap, at: Screen, alpha: f32) {
        // Both sides are premultiplied.
        let px: Vec<u32> = pm.data().chunks_exact(4).map(|s| u32::from_be_bytes([s[3], s[0], s[1], s[2]])).collect();
        self.blit(&px, (pm.width() as usize, pm.height() as usize), at, alpha);
    }

    /// Uploads 0xAARRGGBB pixels.
    pub fn blit(&mut self, px: &[u32], (w, h): (usize, usize), at: Screen, alpha: f32) {
        assert_eq!(px.len(), w * h);
        let (w, h) = (w as i32, h as i32);
        unsafe {
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h; // top-down
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            let mut bits = null_mut();
            let dc = CreateCompatibleDC(null_mut());
            let bmp = CreateDIBSection(dc, &bi, DIB_RGB_COLORS, &mut bits, null_mut(), 0);
            if bmp.is_null() || bits.is_null() {
                DeleteDC(dc);
                return;
            }
            std::slice::from_raw_parts_mut(bits as *mut u32, px.len()).copy_from_slice(px);
            let old = SelectObject(dc, bmp);
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: (alpha.clamp(0.0, 1.0) * 255.0) as u8,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let ok = UpdateLayeredWindow(
                self.hwnd,
                null_mut(),
                &POINT { x: at.x, y: at.y },
                &SIZE { cx: w, cy: h },
                dc,
                &POINT { x: 0, y: 0 },
                0,
                &blend,
                ULW_ALPHA,
            );
            if ok == 0 {
                eprintln!("{}", tf!("Katman çizilemedi ({})", "The overlay could not be drawn ({})", GetLastError()));
            }
            SelectObject(dc, old);
            DeleteObject(bmp);
            DeleteDC(dc);
            if !self.shown {
                ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
                self.shown = true;
            }
        }
    }

    /// Registers a hotkey; `false` if another program owns it.
    pub fn register(&self, id: usize, key: Key) -> bool {
        // MOD_NOREPEAT: holding the key must not turn one press into many.
        let ours = unsafe { RegisterHotKey(self.hwnd, id as i32, key.mods | MOD_NOREPEAT, key.vk) != 0 };
        // Escape is taken only from the game, so it does not matter who else listens for it.
        let ours = ours || key == ESCAPE;
        if ours {
            keep_from_game(self.hwnd, id, key);
        }
        ours
    }

    pub fn unregister(&self, id: usize) {
        unsafe { UnregisterHotKey(self.hwnd, id as i32) };
        KEPT.lock().unwrap().retain(|k| k.1 != id);
    }
}

/// The shortcuts the game must not see: window, id and key.
static KEPT: Mutex<Vec<(isize, usize, Key)>> = Mutex::new(vec![]);
/// The key of a shortcut that is held and was kept from the game; 0 for none.
static HELD: AtomicU32 = AtomicU32::new(0);

/// A registered shortcut still reaches the game, which reads the keyboard directly: the D of Ctrl+D
/// would walk the character and close the stash. So its key is caught first while the game is in front.
fn keep_from_game(hwnd: HWND, id: usize, key: Key) {
    static HOOK: Once = Once::new();
    KEPT.lock().unwrap().push((hwnd as isize, id, key));
    // On a thread of its own, so that drawing never delays the keyboard.
    HOOK.call_once(|| {
        std::thread::spawn(|| unsafe {
            if SetWindowsHookExW(WH_KEYBOARD_LL, Some(caught), GetModuleHandleW(null()), 0).is_null() {
                return;
            }
            let mut m: MSG = std::mem::zeroed();
            while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {}
        });
    });
}

/// Which shortcut a pressed key completes.
fn shortcut(all: &[(isize, usize, Key)], vk: u32, mods: u32) -> Option<(isize, usize)> {
    all.iter().find(|(_, _, k)| k.vk == vk && k.mods == mods).map(|k| (k.0, k.1))
}

/// Looks only for our own shortcuts; every other key passes untouched and nothing is kept.
unsafe extern "system" fn caught(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let pass = || CallNextHookEx(null_mut(), code, wp, lp);
    if code != HC_ACTION as i32 {
        return pass();
    }
    let vk = (*(lp as *const KBDLLHOOKSTRUCT)).vkCode;
    if !matches!(wp as u32, WM_KEYDOWN | WM_SYSKEYDOWN) {
        // The game never saw it go down.
        return if HELD.compare_exchange(vk, 0, SeqCst, SeqCst).is_ok() { 1 } else { pass() };
    }
    if HELD.load(SeqCst) == vk {
        return 1;
    }
    let mods = [(VK_CONTROL, MOD_CONTROL), (VK_SHIFT, MOD_SHIFT), (VK_MENU, MOD_ALT)];
    let mods = mods.iter().filter(|m| down(m.0)).fold(0, |a, m| a | m.1);
    let Some((hwnd, id)) = KEPT.try_lock().ok().and_then(|all| shortcut(&all, vk, mods)) else { return pass() };
    if game_window() != Some(GetForegroundWindow()) {
        return pass();
    }
    HELD.store(vk, SeqCst);
    PostMessageW(hwnd as HWND, WM_HOTKEY, id, 0);
    1
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Key {
    mods: u32,
    vk: u32,
}

/// Escape alone; not something a player can choose as a shortcut.
pub const ESCAPE: Key = Key { mods: 0, vk: VK_ESCAPE as u32 };

/// Parses names such as "F6" or "Shift+F6".
pub fn parse_key(s: &str) -> Result<Key> {
    let mut mods = 0;
    let mut vk = None;
    for part in s.split('+').map(|p| p.trim().to_uppercase()) {
        match part.as_str() {
            "CTRL" => mods |= MOD_CONTROL,
            "SHIFT" => mods |= MOD_SHIFT,
            "ALT" => mods |= MOD_ALT,
            p => {
                let f = p.strip_prefix('F').and_then(|n| n.parse::<u32>().ok()).filter(|n| (1..=24).contains(n));
                vk = match (f, p.as_bytes()) {
                    (Some(n), _) => Some(VK_F1 as u32 + n - 1),
                    (None, [c]) if c.is_ascii_alphanumeric() => Some(*c as u32),
                    _ => bail!(tf!("tanınmayan tuş: '{s}'", "unknown key: '{s}'")),
                };
            }
        }
    }
    match vk {
        Some(vk) => Ok(Key { mods, vk }),
        None => bail!(tf!("tanınmayan tuş: '{s}'", "unknown key: '{s}'")),
    }
}

/// The PoE2 client area, if the game runs and is not minimised, and whether it has focus.
/// While trying things out only a stand-in counts as the game, never the real one.
fn title() -> *const u16 {
    if trial().is_some() { w!("Path of Exile 2 deneme") } else { w!("Path of Exile 2") }
}

pub fn game() -> Option<(Screen, bool)> {
    unsafe {
        // PoE1 uses the same window class, so the title matters.
        let hwnd = FindWindowW(w!("POEWindowClass"), title());
        if hwnd.is_null() || IsIconic(hwnd) != 0 {
            return None;
        }
        let mut r: RECT = std::mem::zeroed();
        let mut o = POINT { x: 0, y: 0 };
        if GetClientRect(hwnd, &mut r) == 0 || ClientToScreen(hwnd, &mut o) == 0 || r.bottom == 0 {
            return None;
        }
        // Typing into one of our panels is still playing.
        let front = GetForegroundWindow();
        Some((Screen { x: o.x, y: o.y, w: r.right, h: r.bottom }, front == hwnd || is_panel(front)))
    }
}

/// Whether a program with this exe name is running.
pub fn running(exe: &str) -> bool {
    use windows_sys::Win32::System::Diagnostics::ToolHelp::*;
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if all == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut p: PROCESSENTRY32W = std::mem::zeroed();
        p.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut more = Process32FirstW(all, &mut p) != 0;
        let mut found = false;
        while more && !found {
            let n = p.szExeFile.iter().position(|c| *c == 0).unwrap_or(p.szExeFile.len());
            found = String::from_utf16_lossy(&p.szExeFile[..n]).eq_ignore_ascii_case(exe);
            more = Process32NextW(all, &mut p) != 0;
        }
        CloseHandle(all);
        found
    }
}

/// Whether a window is one of this program's panels.
fn is_panel(h: HWND) -> bool {
    unsafe {
        let (mut pid, mut name) = (0, [0u16; 32]);
        GetWindowThreadProcessId(h, &mut pid);
        let n = GetClassNameW(h, name.as_mut_ptr(), name.len() as i32).max(0) as usize;
        pid == GetCurrentProcessId() && String::from_utf16_lossy(&name[..n]) == "StashFiyatPanel"
    }
}

pub fn game_open() -> bool {
    game_window().is_some()
}

pub fn game_window() -> Option<HWND> {
    let h = unsafe { FindWindowW(w!("POEWindowClass"), title()) };
    (!h.is_null()).then_some(h)
}

/// Folder of the running game's exe.
pub fn game_folder() -> Option<std::path::PathBuf> {
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(game_window()?, &mut pid);
        let p = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if p.is_null() {
            return None;
        }
        let (mut buf, mut len) = ([0u16; 1024], 1024u32);
        let ok = QueryFullProcessImageNameW(p, PROCESS_NAME_WIN32, buf.as_mut_ptr(), &mut len);
        CloseHandle(p);
        let path = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len as usize]));
        path.parent().filter(|_| ok != 0).map(Into::into)
    }
}

/// Brings the game to the front; `false` if it is not running or Windows refuses.
pub fn focus_game() -> bool {
    let Some(h) = game_window() else { return false };
    unsafe {
        let front = GetForegroundWindow();
        if front == h {
            return true;
        }
        // Windows lets only the program with the last input change the front window,
        // so join that program's input queue for a moment.
        let (us, them) = (GetCurrentThreadId(), GetWindowThreadProcessId(front, null_mut()));
        let joined = us != them && AttachThreadInput(us, them, 1) != 0;
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
        SetForegroundWindow(h);
        if joined {
            AttachThreadInput(us, them, 0);
        }
        for _ in 0..30 {
            if GetForegroundWindow() == h {
                std::thread::sleep(std::time::Duration::from_millis(60)); // let it take the keyboard
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
    false
}

pub fn cursor() -> (i32, i32) {
    let mut p = POINT { x: 0, y: 0 };
    unsafe { GetCursorPos(&mut p) };
    (p.x, p.y)
}

pub fn escape_down() -> bool {
    down(VK_ESCAPE)
}

pub fn button_down() -> bool {
    // The left button of the hand the player uses.
    down(if unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0 { VK_RBUTTON } else { VK_LBUTTON })
}

/// Whether the main key of a shortcut is held.
pub fn held(k: &Key) -> bool {
    HELD.load(SeqCst) == k.vk || down(k.vk as VIRTUAL_KEY)
}

pub fn ctrl_down() -> bool {
    down(VK_CONTROL)
}

fn down(key: VIRTUAL_KEY) -> bool {
    (unsafe { GetAsyncKeyState(key as i32) }) < 0
}

/// The main monitor, for placing the window while the game is not running.
pub fn monitor() -> Screen {
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    Screen { x: 0, y: 0, w, h }
}

/// Lets the command line modes print; the program itself has no console.
pub fn attach_console() {
    unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
}

/// `false` if another copy is already running. Held until the program ends. The mutex and the window
/// classes keep the first name of the program, so that an older version counts as a copy too.
pub fn only_copy() -> bool {
    unsafe {
        let h = CreateMutexW(null(), 0, w!("Local\\StashFiyatTekKopya"));
        h.is_null() || GetLastError() != ERROR_ALREADY_EXISTS
    }
}

/// "10.0.26100"
pub fn windows_version() -> String {
    let get = |name: *const u16| unsafe {
        let (mut buf, mut len) = ([0u16; 64], 128u32);
        let key = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
        let ok = RegGetValueW(HKEY_LOCAL_MACHINE, key, name, RRF_RT_REG_SZ, null_mut(), buf.as_mut_ptr() as _, &mut len) == 0;
        if ok { String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]) } else { "?".into() }
    };
    format!("{} ({})", get(w!("CurrentBuildNumber")), get(w!("DisplayVersion")))
}

const RUN: *const u16 = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
/// The first name of the program: with another one, those who update would have it started twice.
const RUN_NAME: *const u16 = w!("StashFiyat");

/// Whether the user switched off animations in Windows; asked once.
pub fn calm() -> bool {
    static CALM: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *CALM.get_or_init(|| {
        let mut on: i32 = 1;
        let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, &mut on as *mut i32 as *mut _, 0) };
        ok != 0 && on == 0
    })
}

/// Whether Windows starts the program when the user signs in.
pub fn starts_with_windows() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, RUN_NAME, RRF_RT_REG_SZ, null_mut(), null_mut(), null_mut()) == 0 }
}

/// Only the user's own list of programs is changed. While trying things out nothing is.
pub fn start_with_windows(on: bool) -> bool {
    if trial().is_some() {
        println!("Windows ile başlat: {on}");
        return true;
    }
    unsafe {
        if !on {
            return RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, RUN_NAME) == 0;
        }
        let Ok(exe) = std::env::current_exe() else { return false };
        let line: Vec<u16> = format!("\"{}\" sessiz", exe.display()).encode_utf16().chain([0]).collect();
        RegSetKeyValueW(HKEY_CURRENT_USER, RUN, RUN_NAME, REG_SZ, line.as_ptr() as _, line.len() as u32 * 2) == 0
    }
}

/// Lets the user pick a file; `kinds` as "name\0*.ext\0".
pub fn pick_file(kinds: &str) -> Option<std::path::PathBuf> {
    if trial().is_some() {
        return None;
    }
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    let kinds: Vec<u16> = kinds.encode_utf16().chain([0, 0]).collect();
    let mut buf = [0u16; 1024];
    unsafe {
        let mut o: OPENFILENAMEW = std::mem::zeroed();
        o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        o.hwndOwner = GetForegroundWindow();
        (o.lpstrFilter, o.lpstrFile, o.nMaxFile) = (kinds.as_ptr(), buf.as_mut_ptr(), 1024);
        o.Flags = OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY;
        if GetOpenFileNameW(&mut o) == 0 {
            return None;
        }
    }
    let n = buf.iter().position(|c| *c == 0)?;
    Some(String::from_utf16_lossy(&buf[..n]).into())
}

/// Whether Windows itself is set to Turkish.
pub fn speaks_turkish() -> bool {
    (unsafe { windows_sys::Win32::Globalization::GetUserDefaultUILanguage() }) & 0x3ff == 0x1f
}

/// The user's Documents folder, wherever it was moved to.
pub fn documents() -> Option<std::path::PathBuf> {
    if let Some(d) = trial() {
        return Some(d);
    }
    unsafe {
        let mut p = null_mut();
        let ok = SHGetKnownFolderPath(&FOLDERID_Documents, 0, null_mut(), &mut p) == 0;
        let len = (0..).take_while(|&i| ok && *p.add(i) != 0).count();
        let path = ok.then(|| String::from_utf16_lossy(std::slice::from_raw_parts(p, len)).into());
        CoTaskMemFree(p as _);
        path
    }
}

/// The folder with the game's settings and filters.
pub fn game_documents() -> Option<std::path::PathBuf> {
    documents().map(|d| d.join("My Games").join("Path of Exile 2")).filter(|d| d.exists())
}

/// The clock on the wall in seconds since 1970, as the game's log counts it.
pub fn local_time() -> i64 {
    let mut t = unsafe { std::mem::zeroed() };
    unsafe { GetLocalTime(&mut t) };
    let (h, m, s) = (t.wHour as i64, t.wMinute as i64, t.wSecond as i64);
    crate::log::days(t.wYear as i64, t.wMonth as i64, t.wDay as i64) * 86400 + h * 3600 + m * 60 + s
}

/// A stand-in for the user's documents, so trying the page touches neither their filters nor the game.
pub fn trial() -> Option<std::path::PathBuf> {
    if cfg!(debug_assertions) { std::env::var_os("STASH_DENEME").map(Into::into) } else { None }
}

/// Opens an address or a folder with the user's own program for it.
pub fn open(target: &str) -> bool {
    if trial().is_some() {
        println!("aç: {target}");
        return true;
    }
    let t: Vec<u16> = target.encode_utf16().chain([0]).collect();
    unsafe { ShellExecuteW(null_mut(), w!("open"), t.as_ptr(), null(), null(), SW_SHOWNORMAL) as usize > 32 }
}

/// Lets the user choose a picture; blocks until the dialog is closed.
pub fn pick_picture() -> Option<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    if trial().is_some() {
        return None;
    }
    let filter: Vec<u16> = "PNG, JPG, WebP, GIF, BMP\0*.png;*.jpg;*.jpeg;*.webp;*.gif;*.bmp\0\0".encode_utf16().collect();
    let mut path = [0u16; 1024];
    unsafe {
        let mut o: OPENFILENAMEW = std::mem::zeroed();
        o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        o.hwndOwner = FindWindowW(w!("StashFiyatPencere"), null());
        o.lpstrFilter = filter.as_ptr();
        o.lpstrFile = path.as_mut_ptr();
        o.nMaxFile = path.len() as u32;
        // Without NOCHANGEDIR the dialog would move the whole program to another folder.
        o.Flags = OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_HIDEREADONLY;
        if GetOpenFileNameW(&mut o) == 0 {
            return None;
        }
    }
    let len = path.iter().position(|c| *c == 0).unwrap_or(path.len());
    Some(String::from_utf16_lossy(&path[..len]))
}

pub fn alert(text: &str) {
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    unsafe { MessageBoxW(null_mut(), text.as_ptr(), w!("PoE 2 Hermes"), MB_OK | MB_ICONERROR | MB_TOPMOST) };
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_programs_are_found() {
        let me = std::env::current_exe().unwrap();
        assert!(running(&me.file_name().unwrap().to_string_lossy().to_uppercase()));
        assert!(!running("boyle-bir-program-yok.exe"));
    }

    #[test]
    fn only_whole_shortcuts_are_kept_from_the_game() {
        let all = [(1, 7, parse_key("Ctrl+D").unwrap()), (1, 8, parse_key("F2").unwrap())];
        assert_eq!(shortcut(&all, b'D' as u32, MOD_CONTROL), Some((1, 7)));
        assert_eq!(shortcut(&all, 0x71, 0), Some((1, 8)));
        // Walking, and other shortcuts with the same letter.
        assert_eq!(shortcut(&all, b'D' as u32, 0), None);
        assert_eq!(shortcut(&all, b'D' as u32, MOD_CONTROL | MOD_SHIFT), None);
    }

    #[test]
    fn keys() {
        assert_eq!(parse_key("F6").unwrap(), Key { mods: 0, vk: 0x75 });
        assert_eq!(parse_key("Ctrl + F9").unwrap(), Key { mods: MOD_CONTROL, vk: 0x78 });
        assert_eq!(parse_key("shift+f").unwrap().vk, b'F' as u32);
        assert!(parse_key("Shift").is_err());
        assert!(parse_key("F99").is_err());
    }
}
