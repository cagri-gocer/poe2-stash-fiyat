//! Kaydediciyi oyunsuz dener: `poe2-hermes kayitdene <saniye>`; `STASH_KAYIT_PENCERE` ile verilen
//! sınıftaki pencereyi kaydeder. Ölümü `STASH_DENEME` klasöründeki günlükten görür.
//! `poe2-hermes kayitbak <mp4> <saniye> <png>` bir klipten resim çıkarır.

use super::*;

pub fn run(app: Arc<App>, secs: f32) -> Result<()> {
    app.lock().prefs.kayit.acik = true;
    let (a, b) = (app.clone(), app.clone());
    std::thread::spawn(move || a.watch_log());
    std::thread::spawn(move || super::run(&b));
    let began = Instant::now();
    let mut last = None;
    let clips = app.replay.look().library.clips.len();
    let (mut cpu, mut at) = (cpu_time(), Instant::now());
    while began.elapsed().as_secs_f32() < secs {
        std::thread::sleep(Duration::from_millis(100));
        let l = app.replay.look();
        let kind = std::mem::discriminant(&l.state);
        if last != Some((kind, l.saving)) {
            println!("{:5.1} sn: {:?}, yazılan {}", began.elapsed().as_secs_f32(), l.state, l.saving);
            last = Some((kind, l.saving));
        }
        if at.elapsed() > Duration::from_secs(5) {
            let now = cpu_time();
            println!("{:5.1} sn: işlemci %{:.2} (tek çekirdek), {:?}", began.elapsed().as_secs_f32(), (now - cpu) / at.elapsed().as_secs_f64() * 100.0, l.state);
            (cpu, at) = (now, Instant::now());
        }
        let off = app.cfg.cache("kapat");
        if off.exists() {
            let _ = std::fs::remove_file(off);
            app.lock().prefs.kayit.acik = false;
        }
        // Anything written into this file is the key being pressed.
        let key = app.cfg.cache("bas");
        if key.exists() {
            let _ = std::fs::remove_file(key);
            println!("{:5.1} sn: tuş {:?}", began.elapsed().as_secs_f32(), app.keep_clip(Why::Tus));
        }
    }
    let l = app.replay.look();
    for c in l.library.clips.iter().take(l.library.clips.len().saturating_sub(clips)) {
        println!("{}", serde_json::to_string(c)?);
    }
    Ok(())
}

fn cpu_time() -> f64 {
    use windows_sys::Win32::Foundation::FILETIME;
    use windows_sys::Win32::System::Threading::*;
    let z = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
    let (mut a, mut b, mut k, mut u) = (z, z, z, z);
    unsafe { GetProcessTimes(GetCurrentProcess(), &mut a, &mut b, &mut k, &mut u) };
    [k, u].iter().map(|t| ((t.dwHighDateTime as u64) << 32 | t.dwLowDateTime as u64) as f64 / 1e7).sum()
}

pub fn look(file: &str, at: &str, out: &str) -> Result<()> {
    unsafe {
        let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
        windows::Win32::Media::MediaFoundation::MFStartup(windows::Win32::Media::MediaFoundation::MF_VERSION, 0)?;
    }
    let (img, long) = file::picture(Path::new(file), at.parse()?)?;
    println!("{}x{}, {long:.3} sn", img.width(), img.height());
    img.save(out)?;
    Ok(())
}
