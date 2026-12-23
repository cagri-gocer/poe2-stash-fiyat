//! Resim dosyalarını açar. PNG ve JPEG burada, webp ve gif gibi türler Windows'un kendi çözücüsüyle.

use image::RgbaImage;
use std::ffi::c_void;
use std::ptr::null_mut;
use windows_sys::core::GUID;
use windows_sys::Win32::System::Com::*;

pub fn open(path: &str) -> Option<RgbaImage> {
    let bytes = std::fs::read(path).ok()?;
    image::load_from_memory(&bytes).ok().map(|i| i.to_rgba8()).or_else(|| with_windows(path))
}

const FACTORY: GUID = GUID::from_u128(0xcacaf262_9370_4615_a13b_9f5539da4c0a);
const IFACTORY: GUID = GUID::from_u128(0xec5ec8a9_c395_4314_9c77_54d7a935ff70);
const RGBA: GUID = GUID::from_u128(0xf5c7ad2d_6a8d_43dd_a7a8_a29935261ae9);

/// A COM object that is let go when dropped.
struct Com(*mut c_void);

impl Com {
    /// Function number `n` of the object's table.
    unsafe fn method(&self, n: usize) -> *const c_void {
        *(*(self.0 as *const *const *const c_void)).add(n)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        unsafe {
            let release: extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(self.method(2));
            release(self.0);
        }
    }
}

type P = *mut c_void;

fn with_windows(path: &str) -> Option<RgbaImage> {
    let wide: Vec<u16> = path.encode_utf16().chain([0]).collect();
    let got = |hr: i32, p: P| (hr >= 0 && !p.is_null()).then(|| Com(p));
    unsafe {
        CoInitializeEx(null_mut(), COINIT_MULTITHREADED as u32);
        let mut p: P = null_mut();
        let hr = CoCreateInstance(&FACTORY, null_mut(), CLSCTX_INPROC_SERVER, &IFACTORY, &mut p);
        let factory = got(hr, p)?;

        // Numbers are the places of the functions in wincodec.h.
        let decoder: extern "system" fn(P, *const u16, *const GUID, u32, i32, *mut P) -> i32 = std::mem::transmute(factory.method(3));
        let mut p: P = null_mut();
        let hr = decoder(factory.0, wide.as_ptr(), std::ptr::null(), 0x8000_0000, 0, &mut p);
        let file = got(hr, p)?;

        let frame: extern "system" fn(P, u32, *mut P) -> i32 = std::mem::transmute(file.method(13));
        let mut p: P = null_mut();
        let hr = frame(file.0, 0, &mut p);
        let first = got(hr, p)?;

        let converter: extern "system" fn(P, *mut P) -> i32 = std::mem::transmute(factory.method(10));
        let mut p: P = null_mut();
        let hr = converter(factory.0, &mut p);
        let plain = got(hr, p)?;
        let start: extern "system" fn(P, P, *const GUID, i32, P, f64, i32) -> i32 = std::mem::transmute(plain.method(8));
        if start(plain.0, first.0, &RGBA, 0, null_mut(), 0.0, 0) < 0 {
            return None;
        }

        let (mut w, mut h) = (0u32, 0u32);
        let size: extern "system" fn(P, *mut u32, *mut u32) -> i32 = std::mem::transmute(plain.method(3));
        if size(plain.0, &mut w, &mut h) < 0 || w == 0 || h == 0 || w as u64 * h as u64 > 100_000_000 {
            return None;
        }
        let mut px = vec![0u8; w as usize * h as usize * 4];
        let copy: extern "system" fn(P, *const c_void, u32, u32, *mut u8) -> i32 = std::mem::transmute(plain.method(7));
        if copy(plain.0, std::ptr::null(), w * 4, px.len() as u32, px.as_mut_ptr()) < 0 {
            return None;
        }
        RgbaImage::from_raw(w, h, px)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_broken_picture_is_no_picture() {
        let f = std::env::temp_dir().join(format!("poe2-hermes-{}.png", std::process::id()));
        std::fs::write(&f, "yok").unwrap();
        assert!(open(&f.to_string_lossy()).is_none() && open("yok.gif").is_none());
        std::fs::remove_file(f).unwrap();
    }

    #[test]
    fn windows_opens_what_we_cannot() {
        // A red and a blue pixel as a GIF, which the program does not read itself.
        let gif = [
            0x47, 0x49, 0x46, 0x38, 0x39, 0x61, 2, 0, 1, 0, 0x80, 0, 0, 255, 0, 0, 0, 0, 255, 0x2c, 0, 0, 0, 0, 2, 0, 1, 0, 0, 2, 2, 0x44, 0x0a, 0, 0x3b,
        ];
        let f = std::env::temp_dir().join(format!("poe2-hermes-{}.gif", std::process::id()));
        std::fs::write(&f, gif).unwrap();
        let i = open(&f.to_string_lossy()).expect("gif açılmadı");
        std::fs::remove_file(f).unwrap();
        assert_eq!((i.width(), i.height()), (2, 1));
        assert_eq!((i.get_pixel(0, 0).0, i.get_pixel(1, 0).0), ([255, 0, 0, 255], [0, 0, 255, 255]));
    }
}
