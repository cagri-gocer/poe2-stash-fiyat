//! Oyuna yazı gönderme: bir tıklama ya da tuş basışı tek bir sohbet satırı ya da arama yazar.

use crate::capture::{self, Clipboarded};
use crate::window;
use std::time::Duration;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Into {
    /// The chat box; sent at once.
    Chat,
    /// The search box of an open stash, vendor or tree.
    Search,
}

fn pause(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

/// Writes one line into the game.
pub fn send(text: &str, target: Into) -> Result<(), String> {
    let text = text.trim();
    if text.is_empty() || text.chars().count() > 450 || text.chars().any(char::is_control) {
        return Err("Gönderilecek yazı boş, çok uzun ya da tek satır değil".into());
    }
    if !window::focus_game() {
        return Err("Path of Exile 2 açık değil ya da öne getirilemedi".into());
    }
    // Keys still held from the shortcut would turn the paste into something else.
    for _ in 0..50 {
        if !capture::modifiers_down() {
            break;
        }
        pause(10);
    }
    let _keep = Clipboarded::put(text).ok_or("Pano başka bir program tarafından kullanılıyor")?;
    let sent = match target {
        Into::Chat => {
            let opened = capture::press(&[VK_RETURN]);
            pause(60);
            opened && capture::press(&[VK_CONTROL, b'A' as u16]) && capture::press(&[VK_CONTROL, b'V' as u16])
        }
        Into::Search => {
            let opened = capture::press(&[VK_CONTROL, b'F' as u16]);
            pause(60);
            opened && capture::press(&[VK_CONTROL, b'A' as u16]) && capture::press(&[VK_CONTROL, b'V' as u16])
        }
    };
    pause(60);
    if !sent || !capture::press(&[VK_RETURN]) {
        return Err("Tuş gönderilemedi: oyun yönetici modundaysa bunu da öyle çalıştır".into());
    }
    pause(80); // the game must have read the clipboard before it is put back
    Ok(())
}
