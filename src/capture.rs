//! İmlecin altındaki eşyayı oyunun kendi Ctrl+C özelliğiyle okur.
//! Her tuş basışı tek kopyalama yapar; fare asla hareket ettirilmez, oyun belleğine dokunulmaz.

use std::ptr::null_mut;
use std::time::Duration;
use windows_sys::Win32::Foundation::{GlobalFree, HANDLE};
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::Ole::CF_UNICODETEXT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

struct Clipboard;

impl Clipboard {
    fn open() -> Option<Clipboard> {
        for _ in 0..10 {
            if unsafe { OpenClipboard(null_mut()) } != 0 {
                return Some(Clipboard);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        None
    }
}

impl Drop for Clipboard {
    fn drop(&mut self) {
        unsafe { CloseClipboard() };
    }
}

pub fn read_text() -> Option<String> {
    let _c = Clipboard::open()?;
    unsafe {
        let h = GetClipboardData(CF_UNICODETEXT as u32);
        if h.is_null() {
            return None;
        }
        let p = GlobalLock(h) as *const u16;
        if p.is_null() {
            return None;
        }
        let max = GlobalSize(h) / 2;
        let len = (0..max).take_while(|&i| *p.add(i) != 0).count();
        let s = String::from_utf16_lossy(std::slice::from_raw_parts(p, len));
        GlobalUnlock(h);
        Some(s)
    }
}

pub fn write_text(s: &str) {
    let Some(_c) = Clipboard::open() else { return };
    let wide: Vec<u16> = s.encode_utf16().chain([0]).collect();
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
        if h.is_null() {
            return;
        }
        let p = GlobalLock(h) as *mut u16;
        if p.is_null() {
            GlobalFree(h);
            return;
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr(), p, wide.len());
        GlobalUnlock(h);
        EmptyClipboard();
        if SetClipboardData(CF_UNICODETEXT as u32, h as HANDLE).is_null() {
            GlobalFree(h);
        }
    }
}

/// Puts a file on the clipboard, as the Explorer does.
pub fn write_file(path: &std::path::Path) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::Ole::CF_HDROP;
    use windows_sys::Win32::UI::Shell::DROPFILES;
    // A trial pressing every button must leave the player's clipboard alone.
    if crate::window::trial().is_some() {
        return path.is_file();
    }
    let Some(_c) = Clipboard::open() else { return false };
    let name: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
    let head = size_of::<DROPFILES>();
    unsafe {
        let h = GlobalAlloc(GMEM_MOVEABLE, head + name.len() * 2);
        if h.is_null() {
            return false;
        }
        let p = GlobalLock(h) as *mut u8;
        if p.is_null() {
            GlobalFree(h);
            return false;
        }
        let mut d: DROPFILES = std::mem::zeroed();
        (d.pFiles, d.fWide) = (head as u32, 1);
        std::ptr::write_unaligned(p as *mut DROPFILES, d);
        std::ptr::copy_nonoverlapping(name.as_ptr() as *const u8, p.add(head), name.len() * 2);
        GlobalUnlock(h);
        EmptyClipboard();
        if SetClipboardData(CF_HDROP as u32, h as HANDLE).is_null() {
            GlobalFree(h);
            return false;
        }
    }
    true
}

/// Presses the keys together and releases them in reverse order.
pub fn press(keys: &[u16]) -> bool {
    press_for(keys, Duration::ZERO)
}

/// Like [`press`], with the keys held for a while in between.
fn press_for(keys: &[u16], hold: Duration) -> bool {
    let key = |vk: u16, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: unsafe { MapVirtualKeyW(vk as u32, MAPVK_VK_TO_VSC) } as u16,
                dwFlags: if up { KEYEVENTF_KEYUP } else { 0 },
                time: 0,
                dwExtraInfo: 0,
            },
        },
    };
    let send = |seq: &[INPUT]| unsafe { SendInput(seq.len() as u32, seq.as_ptr(), size_of::<INPUT>() as i32) == seq.len() as u32 };
    let down: Vec<INPUT> = keys.iter().map(|k| key(*k, false)).collect();
    let up: Vec<INPUT> = keys.iter().rev().map(|k| key(*k, true)).collect();
    if hold.is_zero() {
        return send(&[down, up].concat());
    }
    let pressed = send(&down);
    std::thread::sleep(hold);
    // Released even if not all of it arrived: a key must never stay down.
    send(&up) && pressed
}

/// How long the game needs to see a key held: a few pictures even at 40 per second. When Alt comes and
/// goes within one picture the game misses the release and leaves the item's box on the screen.
const SEEN: Duration = Duration::from_millis(80);

/// The player still holds Alt from the shortcut, and nothing else that would mix with ours.
fn only_alt_down() -> bool {
    let down = |k: u16| (unsafe { GetAsyncKeyState(k as i32) }) < 0;
    down(VK_MENU) && !down(VK_CONTROL) && !down(VK_SHIFT)
}

pub fn modifiers_down() -> bool {
    [VK_CONTROL, VK_SHIFT, VK_MENU].iter().any(|k| unsafe { GetAsyncKeyState(*k as i32) } < 0)
}

/// Puts text on the clipboard and the previous text back when dropped.
pub struct Clipboarded(Option<String>);

impl Clipboarded {
    pub fn put(text: &str) -> Option<Clipboarded> {
        let before = read_text();
        write_text(text);
        (read_text().as_deref() == Some(text)).then_some(Clipboarded(before))
    }
}

impl Drop for Clipboarded {
    fn drop(&mut self) {
        if let Some(b) = &self.0 {
            write_text(b);
        }
    }
}

pub enum Copied {
    Text(String),
    /// The game copied nothing: no item under the cursor.
    Nothing,
    /// Windows refused the key press, typically because the game runs as administrator.
    Blocked,
}

/// Copies the hovered item and puts the user's previous clipboard text back.
/// `detailed` asks for the view with modifier tiers, falling back to the plain one.
pub fn copy_hovered(detailed: bool) -> Copied {
    // Keys still held from the shortcut would mix with ours: the game then takes our Alt for a tap
    // on its own and pins the item's box to the screen, and the letter walks the character.
    // Alt alone is part of what we send anyway, and letting go of it first would be such a tap.
    let mut held = false;
    for _ in 0..80 {
        held = detailed && only_alt_down();
        if held || !modifiers_down() {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // A number may still have the keyboard in the search panel.
    if !crate::window::focus_game() {
        return Copied::Nothing;
    }
    let before = read_text();
    let ways: &[&[u16]] = if held {
        &[&[VK_CONTROL, b'C' as u16], &[VK_CONTROL, VK_MENU, b'C' as u16]]
    } else if detailed {
        &[&[VK_CONTROL, VK_MENU, b'C' as u16], &[VK_CONTROL, b'C' as u16]]
    } else {
        &[&[VK_CONTROL, b'C' as u16]]
    };
    for keys in ways {
        let seq = unsafe { GetClipboardSequenceNumber() };
        if !press_for(keys, SEEN) {
            return Copied::Blocked;
        }
        for _ in 0..25 {
            std::thread::sleep(Duration::from_millis(10));
            if unsafe { GetClipboardSequenceNumber() } != seq {
                let text = read_text();
                if let Some(b) = before {
                    write_text(&b);
                }
                return text.map_or(Copied::Nothing, Copied::Text);
            }
        }
    }
    Copied::Nothing
}
