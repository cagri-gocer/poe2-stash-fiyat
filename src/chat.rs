//! Oyuna yazı gönderme: bir tıklama ya da tuş basışı tek bir sohbet satırı ya da arama yazar.

use crate::capture::{self, Clipboarded};
use crate::lang::t;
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
        return Err(t("Gönderilecek yazı boş, çok uzun ya da tek satır değil", "The text is empty, too long or more than one line").into());
    }
    if crate::actions::trial() {
        println!("oyuna yazılacaktı: {text}");
        return Ok(());
    }
    if !window::focus_game() {
        return Err(t("Path of Exile 2 açık değil ya da öne getirilemedi", "Path of Exile 2 is not running or could not be brought to the front").into());
    }
    // Keys still held from the shortcut would turn the paste into something else.
    for _ in 0..50 {
        if !capture::modifiers_down() {
            break;
        }
        pause(10);
    }
    let _keep = Clipboarded::put(text).ok_or(t("Pano başka bir program tarafından kullanılıyor", "Another program is using the clipboard"))?;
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
        return Err(t("Tuş gönderilemedi: oyun yönetici modundaysa bunu da öyle çalıştır", "The key press was refused: if the game runs as administrator, run this program so too").into());
    }
    pause(80); // the game must have read the clipboard before it is put back
    Ok(())
}
