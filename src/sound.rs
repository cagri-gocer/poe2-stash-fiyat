//! Haber sesleri: birkaçı burada hesaplanır, oyuncu kendi .wav dosyasını da seçebilir.

use crate::lang::t;
use std::f32::consts::TAU;
use std::sync::Mutex;
use windows_sys::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

const RATE: usize = 44100;
/// Bigger files are music, not signals.
const LARGEST: u64 = 8 << 20;

/// Name in the settings and the names shown.
pub const OWN: [(&str, &str, &str); 5] =
    [("can", "Çan", "Bell"), ("altin", "Altın", "Coins"), ("cam", "Cam", "Glass"), ("kapi", "Kapı", "Knock"), ("arp", "Arp", "Harp")];

/// What a sound is called: one of ours, or the name of the player's file.
pub fn title(id: &str) -> String {
    match OWN.iter().find(|o| o.0 == id) {
        Some(o) => t(o.1, o.2).into(),
        None => std::path::Path::new(id).file_name().map_or(id.into(), |n| n.to_string_lossy().into_owned()),
    }
}

/// A struck tone: start, pitch, strength, how long it rings, and its overtones.
type Tone = (f32, f32, f32, f32, &'static [(f32, f32)]);

const BELL: &[(f32, f32)] = &[(1.0, 1.0), (2.0, 0.5), (2.76, 0.35), (5.4, 0.15)];
const COIN: &[(f32, f32)] = &[(1.0, 1.0), (1.51, 0.7), (2.63, 0.5), (3.9, 0.3)];
const GLASS: &[(f32, f32)] = &[(1.0, 1.0), (2.32, 0.25), (4.25, 0.1)];
const WOOD: &[(f32, f32)] = &[(1.0, 1.0), (1.6, 0.6), (2.4, 0.3)];
const STRING: &[(f32, f32)] = &[(1.0, 1.0), (2.0, 0.45), (3.0, 0.22), (4.0, 0.1)];

fn tones(id: &str) -> Vec<Tone> {
    match id {
        "altin" => vec![(0.0, 2100.0, 0.5, 0.16, COIN), (0.07, 2650.0, 0.6, 0.2, COIN), (0.15, 2350.0, 0.5, 0.18, COIN), (0.21, 3150.0, 0.7, 0.45, COIN)],
        "cam" => vec![(0.0, 1318.5, 0.6, 0.5, GLASS), (0.12, 1760.0, 0.7, 0.8, GLASS)],
        "kapi" => vec![(0.0, 190.0, 1.0, 0.07, WOOD), (0.17, 175.0, 0.9, 0.09, WOOD), (0.42, 880.0, 0.35, 0.5, GLASS)],
        "arp" => vec![(0.0, 392.0, 0.6, 0.6, STRING), (0.09, 493.9, 0.6, 0.6, STRING), (0.18, 587.3, 0.6, 0.7, STRING), (0.27, 784.0, 0.7, 1.0, STRING)],
        _ => vec![(0.0, 784.0, 0.7, 0.6, BELL), (0.16, 1174.7, 0.7, 0.9, BELL)],
    }
}

fn make(id: &str, volume: f32) -> Vec<u8> {
    let all = tones(id);
    let secs = all.iter().map(|x| x.0 + x.3 * 2.2).fold(0.2, f32::max);
    let mut pcm = vec![0f32; (secs * RATE as f32) as usize];
    for (start, pitch, strength, ring, over) in all {
        let from = (start * RATE as f32) as usize;
        for (i, s) in pcm[from..].iter_mut().enumerate() {
            let x = i as f32 / RATE as f32;
            // A few milliseconds to rise, so nothing clicks; high overtones fade first.
            let rise = (x / 0.004).min(1.0);
            *s += over.iter().map(|(k, a)| (TAU * pitch * k * x).sin() * a * (-x * (1.0 + 0.6 * k) * 1.6 / ring).exp()).sum::<f32>() * strength * rise;
        }
    }
    let peak = pcm.iter().fold(0.01f32, |m, v| m.max(v.abs()));
    let end = pcm.len();
    let samples: Vec<i16> = pcm
        .iter()
        .enumerate()
        .map(|(i, v)| (v / peak * volume * 0.8 * ((end - i) as f32 / 900.0).min(1.0) * 32767.0) as i16)
        .collect();
    wav(&samples)
}

fn wav(samples: &[i16]) -> Vec<u8> {
    let n = samples.len() as u32 * 2;
    let mut out = Vec::with_capacity(n as usize + 44);
    out.extend(b"RIFF");
    out.extend((36 + n).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16u32.to_le_bytes());
    out.extend([1u16, 1].iter().flat_map(|v| v.to_le_bytes()));
    out.extend([RATE as u32, RATE as u32 * 2].iter().flat_map(|v| v.to_le_bytes()));
    out.extend([2u16, 16].iter().flat_map(|v| v.to_le_bytes()));
    out.extend(b"data");
    out.extend(n.to_le_bytes());
    out.extend(samples.iter().flat_map(|v| v.to_le_bytes()));
    out
}

/// Makes a 16 bit file quieter; other kinds play as they are. `None` if it is no sound file.
fn quieter(mut b: Vec<u8>, volume: f32) -> Option<Vec<u8>> {
    if b.len() < 44 || &b[..4] != b"RIFF" || &b[8..12] != b"WAVE" {
        return None;
    }
    let (mut at, mut bits, mut found) = (12usize, 0, false);
    while at + 8 <= b.len() {
        let size = u32::from_le_bytes(b[at + 4..at + 8].try_into().ok()?) as usize;
        let body = at + 8;
        let end = body.checked_add(size)?.min(b.len());
        match &b[at..at + 4] {
            b"fmt " if end - body >= 16 && b[body] == 1 => bits = b[body + 14],
            b"data" => {
                found = true;
                if bits == 16 {
                    for s in b[body..end].chunks_exact_mut(2) {
                        let v = (i16::from_le_bytes([s[0], s[1]]) as f32 * volume) as i16;
                        s.copy_from_slice(&v.to_le_bytes());
                    }
                }
            }
            _ => {}
        }
        at = end + (size & 1);
    }
    found.then_some(b)
}

fn read(path: &str) -> Option<Vec<u8>> {
    let small = std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= LARGEST);
    small.then(|| std::fs::read(path).ok()).flatten()
}

/// Says why a file cannot be used as a sound.
pub fn check(path: &str) -> Result<(), String> {
    let ok = read(path).and_then(|b| quieter(b, 1.0)).is_some();
    if ok { Ok(()) } else { Err(t("Bu dosya çalınamaz: 8 MB'tan küçük bir .wav seç", "This file cannot be played: choose a .wav below 8 MB").into()) }
}

/// Windows reads the sound from here while it plays.
static PLAYING: Mutex<Vec<u8>> = Mutex::new(vec![]);

/// Plays a sound without waiting for it; a file that is gone is replaced by the bell.
pub fn play(id: &str, volume: f32) {
    if crate::window::trial().is_some() || cfg!(test) {
        return println!("ses: {id}");
    }
    let id = id.to_string();
    std::thread::spawn(move || {
        let volume = volume.clamp(0.0, 1.0);
        let own = OWN.iter().any(|o| o.0 == id);
        let sound = if own { None } else { read(&id).and_then(|b| quieter(b, volume)) }.unwrap_or_else(|| make(&id, volume));
        let mut now = PLAYING.lock().unwrap_or_else(|e| e.into_inner());
        unsafe {
            // The last one has to stop before its memory goes.
            PlaySoundW(std::ptr::null(), std::ptr::null_mut(), 0);
            *now = sound;
            PlaySoundW(now.as_ptr() as _, std::ptr::null_mut(), SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
        }
    });
}

/// Windows' own window for picking a file.
pub fn choose_file() -> Option<String> {
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    if crate::window::trial().is_some() {
        return None;
    }
    let filter: Vec<u16> = "WAV\0*.wav\0\0".encode_utf16().collect();
    let mut file = [0u16; 1024];
    unsafe {
        let mut o: OPENFILENAMEW = std::mem::zeroed();
        o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        o.lpstrFilter = filter.as_ptr();
        o.lpstrFile = file.as_mut_ptr();
        o.nMaxFile = file.len() as u32;
        o.Flags = OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER;
        o.hwndOwner = windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow();
        if GetOpenFileNameW(&mut o) == 0 {
            return None;
        }
    }
    let n = file.iter().position(|c| *c == 0).unwrap_or(0);
    Some(String::from_utf16_lossy(&file[..n]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sounds_are_whole_files_of_their_own() {
        let mut seen = vec![];
        for (id, ..) in OWN {
            let s = make(id, 0.5);
            assert_eq!(u32::from_le_bytes(s[4..8].try_into().unwrap()) as usize + 8, s.len());
            assert!(s.len() < 400_000 && !seen.contains(&s), "{id}");
            let loud = s[44..].chunks_exact(2).map(|b| i16::from_le_bytes([b[0], b[1]]).unsigned_abs()).max().unwrap();
            assert!((9_000..=14_000).contains(&loud), "{id} {loud}");
            seen.push(s);
        }
    }

    #[test]
    fn own_files_get_quieter_and_others_are_refused() {
        let s = quieter(wav(&[1000, -1000]), 0.5).unwrap();
        assert_eq!(s[44..], wav(&[500, -500])[44..]);
        assert!(quieter(vec![0; 100], 0.5).is_none() && quieter(b"RIFF".to_vec(), 1.0).is_none());
        // A size that lies must not reach past the end.
        let mut bad = wav(&[1; 40]);
        bad[40..44].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(quieter(bad, 0.5).is_some());
    }
}
