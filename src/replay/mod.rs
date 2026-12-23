//! Tekrar kaydedici: oyun açıkken son saniyeleri bellekte tutar; ölünce ya da tuşa basınca
//! öncesi ve sonrasıyla bir .mp4 olarak saklar. Kapalıyken hiçbir şey çalışmaz.

pub mod file;
#[cfg(debug_assertions)]
pub mod probe;
mod sound;
mod video;

use crate::app::App;
use crate::lang::t;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use sound::Sound;
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};
use video::{Camera, Packet, Shape, SECOND};

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Boy {
    P720,
    #[default]
    P1080,
    /// As large as the game.
    Oyun,
}

/// What the player chose; part of the window's settings.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Settings {
    pub acik: bool,
    /// Save a clip on every death.
    pub olum: bool,
    pub ses: bool,
    /// Seconds kept from before and after the moment.
    pub once: u32,
    pub sonra: u32,
    pub fps: u32,
    pub boy: Boy,
    pub tus: String,
    /// Empty: `cache/kayitlar`.
    pub klasor: String,
    /// Gigabytes all clips together may take.
    pub kota: u32,
}

impl Default for Settings {
    fn default() -> Settings {
        Settings { acik: false, olum: true, ses: true, once: 20, sonra: 5, fps: 30, boy: Boy::P1080, tus: "Ctrl+Shift+R".into(), klasor: String::new(), kota: 5 }
    }
}

impl Settings {
    pub fn folder(&self, cache: &Path) -> PathBuf {
        if self.klasor.trim().is_empty() { cache.join("kayitlar") } else { PathBuf::from(self.klasor.trim()) }
    }

    /// How much is kept in memory: a little more than one clip.
    fn keep(&self) -> i64 {
        (self.once + self.sonra + 4) as i64 * SECOND
    }

    /// Whether another recording has to be started for these.
    fn same_picture(&self, o: &Settings) -> bool {
        (self.fps, self.boy, self.ses) == (o.fps, o.boy, o.ses) && self.keep() == o.keep()
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Why {
    Olum,
    Tus,
}

/// A finished clip in the folder.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Clip {
    /// Name in the folder; the picture beside it ends in .jpg.
    pub file: String,
    /// What the player calls it.
    #[serde(default)]
    pub name: String,
    /// Local time in seconds.
    pub at: i64,
    pub map: String,
    pub why: Why,
    pub secs: f32,
    /// Seconds from the start to the moment itself.
    pub before: f32,
    pub bytes: u64,
    #[serde(default)]
    pub fav: bool,
    #[serde(default)]
    pub sound: bool,
}

const INDEX: &str = "kayitlar.json";
/// End of files still being written.
const HALF: &str = ".yaziliyor.mp4";

/// The clips of one folder, newest first. Only files named in its list are ever deleted.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Library {
    pub dir: PathBuf,
    pub clips: Vec<Clip>,
}

impl Library {
    pub fn open(dir: PathBuf) -> Library {
        // Clips that were being written when the computer went down.
        for f in std::fs::read_dir(&dir).into_iter().flatten().flatten() {
            if f.file_name().to_string_lossy().ends_with(HALF) {
                let _ = std::fs::remove_file(f.path());
            }
        }
        let mut clips: Vec<Clip> = std::fs::read(dir.join(INDEX)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        // A list from elsewhere must not lead out of the folder.
        clips.retain(|c| plain(&c.file) && dir.join(&c.file).is_file());
        clips.sort_by_key(|c| std::cmp::Reverse(c.at));
        Library { dir, clips }
    }

    fn save(&self) -> std::io::Result<()> {
        std::fs::write(self.dir.join(INDEX), serde_json::to_vec_pretty(&self.clips)?)
    }

    pub fn bytes(&self) -> u64 {
        self.clips.iter().map(|c| c.bytes).sum()
    }

    pub fn video(&self, c: &Clip) -> PathBuf {
        self.dir.join(&c.file)
    }

    pub fn picture(&self, c: &Clip) -> PathBuf {
        self.dir.join(&c.file).with_extension("jpg")
    }

    fn add(&mut self, c: Clip, quota: u64) -> std::io::Result<()> {
        self.clips.insert(0, c);
        for file in over(&self.clips, quota) {
            let p = self.dir.join(&file);
            let _ = std::fs::remove_file(p.with_extension("jpg"));
            if std::fs::remove_file(&p).is_ok() || !p.exists() {
                self.clips.retain(|c| c.file != file);
            }
        }
        self.save()
    }
}

/// A bare file name.
fn plain(name: &str) -> bool {
    !name.is_empty() && !name.contains(['/', '\\', ':']) && name != ".." && name.ends_with(".mp4")
}

/// The oldest clips that have to go to fit the quota; never a favourite, never the newest.
/// `all` is sorted newest first.
fn over(all: &[Clip], quota: u64) -> Vec<String> {
    let mut sum: u64 = all.iter().map(|c| c.bytes).sum();
    let mut out = vec![];
    for c in all.iter().skip(1).rev().filter(|c| !c.fav) {
        if sum <= quota {
            break;
        }
        sum -= c.bytes;
        out.push(c.file.clone());
    }
    out
}

/// The last coded pictures, always beginning with one that stands alone.
#[derive(Default)]
struct Ring {
    packets: VecDeque<Packet>,
    bytes: usize,
}

impl Ring {
    fn push(&mut self, p: Packet, keep: i64) {
        if self.packets.is_empty() && !p.key {
            return;
        }
        self.bytes += p.data.len();
        let from = p.time - keep;
        self.packets.push_back(p);
        // A group goes as a whole once the next one reaches back far enough.
        while let Some(n) = self.packets.iter().skip(1).position(|p| p.key).filter(|n| self.packets[n + 1].time <= from) {
            for p in self.packets.drain(..=n) {
                self.bytes -= p.data.len();
            }
        }
    }

    /// Pictures from `from` (or a little earlier, where one stands alone) to `to`.
    fn cut(&self, from: i64, to: i64) -> Vec<Packet> {
        let first = self.packets.iter().rposition(|p| p.key && p.time <= from).unwrap_or(0);
        self.packets.iter().skip(first).take_while(|p| p.time <= to).cloned().collect()
    }

    fn secs(&self) -> f32 {
        self.packets.front().zip(self.packets.back()).map_or(0.0, |(a, b)| (b.time - a.time) as f32 / SECOND as f32)
    }
}

/// A moment to keep.
#[derive(Clone, Debug)]
struct Order {
    why: Why,
    at: i64,
    /// Local time in seconds, for the name.
    local: i64,
    map: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum State {
    #[default]
    Off,
    /// The game is not open or minimised.
    Waiting,
    Recording(Info),
    Problem(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Info {
    pub w: u32,
    pub h: u32,
    pub fps: u32,
    pub encoder: String,
    /// Coded by the processor, as the graphics card has no encoder.
    pub software: bool,
    pub sound: bool,
    /// Seconds and megabytes held in memory.
    pub secs: u32,
    pub mb: u32,
    pub dropped: u32,
}

/// What the page shows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Look {
    pub state: State,
    pub library: Library,
    /// Clips still being finished.
    pub saving: usize,
}

#[derive(Default)]
pub struct Recorder {
    look: Mutex<Look>,
    orders: Mutex<Vec<Order>>,
    version: AtomicU64,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The clock pictures and sound are stamped with, in 100 ns.
pub fn now() -> i64 {
    use windows_sys::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    let (mut c, mut f) = (0, 1);
    unsafe {
        QueryPerformanceCounter(&mut c);
        QueryPerformanceFrequency(&mut f);
    }
    (c as i128 * SECOND as i128 / f.max(1) as i128) as i64
}

/// The game's own threads go first.
fn quiet_thread() {
    use windows_sys::Win32::System::Threading::*;
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
}

/// The game's window and its process, unless it is minimised.
fn game() -> Option<(isize, u32)> {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    let h = probe_window().or_else(crate::window::game_window)?;
    let mut pid = 0;
    unsafe {
        if IsIconic(h) != 0 || GetWindowThreadProcessId(h, &mut pid) == 0 {
            return None;
        }
    }
    Some((h as isize, pid))
}

/// While trying things out another window class can stand in for the game.
fn probe_window() -> Option<windows_sys::Win32::Foundation::HWND> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let class: Vec<u16> = std::env::var("STASH_KAYIT_PENCERE").ok()?.encode_utf16().chain([0]).collect();
    let h = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::FindWindowW(class.as_ptr(), std::ptr::null()) };
    (!h.is_null()).then_some(h)
}

impl Recorder {
    pub fn look(&self) -> Look {
        lock(&self.look).clone()
    }

    /// Rises with every change the page has to show.
    pub fn version(&self) -> u64 {
        self.version.load(Ordering::Relaxed)
    }

    fn change(&self, f: impl FnOnce(&mut Look)) {
        let mut l = lock(&self.look);
        let before = l.clone();
        f(&mut l);
        if *l != before {
            self.version.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn state(&self, s: State) {
        self.change(|l| l.state = s);
    }

    /// Reads the folder the settings name, if it is another one than before.
    pub fn open(&self, dir: PathBuf) {
        self.change(|l| {
            if l.library.dir != dir {
                l.library = Library::open(dir);
            }
        });
    }

    /// Keeps this moment; `Err` says why that is not possible.
    pub fn keep(&self, why: Why, map: String, local: i64) -> Result<(), String> {
        match &lock(&self.look).state {
            State::Recording(_) => {}
            State::Off => return Err(t("Kayıt kapalı", "Recording is off").into()),
            State::Waiting => return Err(t("Kayıt için oyun açık olmalı", "The game must be open to record").into()),
            State::Problem(p) => return Err(p.clone()),
        }
        let at = now();
        let mut all = lock(&self.orders);
        // One press too many is still one moment.
        if !all.iter().any(|o| o.why == why && at - o.at < 2 * SECOND) {
            all.push(Order { why, at, local, map });
        }
        Ok(())
    }

    fn edit(&self, file: &str, f: impl FnOnce(&mut Clip)) -> Result<(), String> {
        let mut r = Ok(());
        self.change(|l| {
            if let Some(c) = l.library.clips.iter_mut().find(|c| c.file == file) {
                f(c);
                r = l.library.save().map_err(|e| tf!("Kaydedilemedi: {e}", "Could not be saved: {e}"));
            }
        });
        r
    }

    pub fn rename(&self, file: &str, name: &str) -> Result<(), String> {
        let name: String = name.trim().chars().filter(|c| !c.is_control()).take(80).collect();
        self.edit(file, |c| c.name = name)
    }

    pub fn favourite(&self, file: &str, on: bool) -> Result<(), String> {
        self.edit(file, |c| c.fav = on)
    }

    /// Puts a clip into the recycle bin.
    pub fn delete(&self, file: &str) -> Result<(), String> {
        let lib = lock(&self.look).library.clone();
        let Some(c) = lib.clips.iter().find(|c| c.file == file) else { return Ok(()) };
        if !recycle(&[lib.video(c), lib.picture(c)]) {
            return Err(t("Dosya geri dönüşüm kutusuna atılamadı; bir oynatıcıda açık olabilir", "The file could not be moved to the recycle bin; it may be open in a player").into());
        }
        let mut r = Ok(());
        self.change(|l| {
            l.library.clips.retain(|c| c.file != file);
            r = l.library.save().map_err(|e| tf!("Kaydedilemedi: {e}", "Could not be saved: {e}"));
        });
        r
    }
}

fn recycle(files: &[PathBuf]) -> bool {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::Shell::*;
    if crate::window::trial().is_some() {
        return files.iter().filter(|f| f.exists()).all(|f| std::fs::remove_file(f).is_ok());
    }
    let mut list: Vec<u16> = vec![];
    for f in files.iter().filter(|f| f.exists()) {
        list.extend(f.as_os_str().encode_wide().chain([0]));
    }
    if list.is_empty() {
        return true;
    }
    list.push(0);
    unsafe {
        let mut op: SHFILEOPSTRUCTW = std::mem::zeroed();
        op.wFunc = FO_DELETE;
        op.pFrom = list.as_ptr();
        op.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_NOERRORUI | FOF_SILENT) as u16;
        SHFileOperationW(&mut op) == 0 && op.fAnyOperationsAborted == 0
    }
}

// ---- the recording ----

const LOOK: Duration = Duration::from_millis(700);

/// Runs for as long as the program does; sleeps while recording is off.
pub fn run(app: &Arc<App>) {
    quiet_thread();
    // For trying the slow way on a computer that has the fast one.
    let forced = cfg!(debug_assertions) && std::env::var_os("STASH_KAYIT_YAZILIM").is_some();
    let (mut ready, mut software) = (false, forced);
    loop {
        let set = app.lock().prefs.kayit.clone();
        app.replay.open(set.folder(&app.cfg.dir.join("cache")));
        if !set.acik {
            software = forced;
            app.replay.state(State::Off);
            std::thread::sleep(LOOK);
            continue;
        }
        let Some((window, pid)) = game() else {
            app.replay.state(State::Waiting);
            std::thread::sleep(LOOK);
            continue;
        };
        if !ready {
            // Media Foundation is only loaded for those who record.
            ready = unsafe {
                let _ = windows::Win32::System::WinRT::RoInitialize(windows::Win32::System::WinRT::RO_INIT_MULTITHREADED);
                windows::Win32::Media::MediaFoundation::MFStartup(windows::Win32::Media::MediaFoundation::MF_VERSION, 0).is_ok()
            };
        }
        lock(&app.replay.orders).clear();
        let began = Instant::now();
        if let Err(e) = session(app, &set, window, pid, software) {
            eprintln!("Kayıt durdu: {e:#}");
            if game().is_none() {
                continue; // it was only closed
            }
            if !software && began.elapsed() < Duration::from_secs(10) {
                software = true;
                continue;
            }
            software = forced;
            app.replay.state(State::Problem(tf!("Kayıt yapılamıyor: {e:#}", "Cannot record: {e:#}")));
            for _ in 0..20 {
                std::thread::sleep(LOOK);
                if app.lock().prefs.kayit != set {
                    break;
                }
            }
        }
    }
}

/// Records one window until it goes away, recording is turned off or set differently.
fn session(app: &Arc<App>, set: &Settings, window: isize, pid: u32, software: bool) -> Result<()> {
    let keep = set.keep();
    let mut camera = Camera::new(window, set, software)?;
    let mut sound = None;
    if set.ses {
        match Sound::start(pid, keep) {
            Ok(s) => sound = Some(s),
            Err(e) => eprintln!("Ses alınamıyor: {e:#}"),
        }
    }
    let mut ring = Ring::default();
    let mut waiting: Vec<Order> = vec![];
    let mut set = set.clone();
    let step = Duration::from_nanos(1_000_000_000 / camera.shape.fps as u64);
    let (mut next, mut looked) = (Instant::now(), Instant::now() - LOOK);
    let began = Instant::now();
    let flush = |ring: &Ring, camera: &Camera, sound: &Option<Sound>, set: &Settings, o: Order| finish(app, ring, &camera.shape, sound, set, o);
    loop {
        for p in camera.step(now())? {
            ring.push(p, keep);
        }
        if ring.packets.is_empty() && began.elapsed() > Duration::from_secs(8) {
            anyhow::bail!("{}", t("oyundan görüntü gelmiyor", "no picture comes from the game"));
        }
        waiting.append(&mut lock(&app.replay.orders));
        let t = now();
        let after = set.sonra as i64 * SECOND;
        // The encoder is a moment behind.
        for o in waiting.extract_if(.., |o| t > o.at + after + SECOND / 4) {
            flush(&ring, &camera, &sound, &set, o);
        }
        if looked.elapsed() >= LOOK {
            looked = Instant::now();
            camera.follow();
            let info = Info {
                w: camera.shape.w,
                h: camera.shape.h,
                fps: camera.shape.fps,
                encoder: camera.encoder().into(),
                software,
                sound: sound.as_ref().is_some_and(|s| s.works.load(Ordering::Relaxed)),
                secs: ring.secs() as u32,
                mb: ((ring.bytes + 1_000_000 - 1) / 1_000_000) as u32,
                dropped: camera.dropped,
            };
            app.replay.state(State::Recording(info));
            let new = app.lock().prefs.kayit.clone();
            let gone = game().map(|g| g.0) != Some(window);
            if gone || !new.acik || !new.same_picture(&set) {
                // What was asked for is kept, as far as it got.
                for o in waiting.drain(..) {
                    flush(&ring, &camera, &sound, &set, o);
                }
                return Ok(());
            }
            set = new;
        }
        next += step;
        let now = Instant::now();
        if next > now {
            std::thread::sleep(next - now);
        } else {
            next = now;
        }
    }
}

/// Cuts a moment out of the memory and writes it on a thread of its own.
fn finish(app: &Arc<App>, ring: &Ring, shape: &Shape, sound: &Option<Sound>, set: &Settings, o: Order) {
    let packets = ring.cut(o.at - set.once as i64 * SECOND, o.at + set.sonra as i64 * SECOND);
    let (Some(a), Some(b)) = (packets.first().map(|p| p.time), packets.last().map(|p| p.time)) else { return };
    let tape = sound.as_ref().map(|s| s.tape.clone());
    let (shape, dir, quota) = (shape.clone(), set.folder(&app.cfg.dir.join("cache")), set.kota.max(1) as u64 * 1_000_000_000);
    app.replay.change(|l| l.saving += 1);
    let me = app.clone();
    std::thread::spawn(move || {
        quiet_thread();
        let pcm = tape.map(|t| lock(&t).cut(a, b + SECOND / shape.fps as i64));
        let r = store(&dir, &shape, &packets, pcm.as_deref(), &o);
        let mut said = match &r {
            Ok(c) => tf!("Kayıt hazır: {} sn, {}", "Clip saved: {} s, {}", c.secs.round(), c.map),
            Err(e) => tf!("Kayıt yazılamadı: {e:#}", "The clip could not be written: {e:#}"),
        };
        me.replay.change(|l| {
            l.saving -= 1;
            if let Ok(c) = r {
                if l.library.dir != dir {
                    l.library = Library::open(dir.clone());
                }
                if let Err(e) = l.library.add(c, quota) {
                    said = tf!("Kayıt listesi yazılamadı: {e}", "The list of clips could not be written: {e}");
                }
            }
        });
        me.lock().tell(said.trim_end_matches([',', ' ']));
    });
}

fn file_name(o: &Order) -> String {
    let (d, s) = (o.local.div_euclid(86400), o.local.rem_euclid(86400));
    let (y, m, day) = date(d);
    let map: String = o.map.chars().filter(|c| c.is_alphanumeric() || *c == ' ').collect();
    let why = match o.why {
        Why::Olum => t("olum", "death"),
        Why::Tus => t("kayit", "clip"),
    };
    format!("{y}-{m:02}-{day:02} {:02}.{:02}.{:02} {map} {why}.mp4", s / 3600, s / 60 % 60, s % 60).replace("  ", " ")
}

/// Year, month and day of a day counted from 1970.
fn date(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1)
}

fn store(dir: &Path, shape: &Shape, packets: &[Packet], pcm: Option<&[u8]>, o: &Order) -> Result<Clip> {
    std::fs::create_dir_all(dir).with_context(|| dir.display().to_string())?;
    let file = file_name(o);
    let path = dir.join(&file);
    let half = dir.join(format!("{}{HALF}", file.trim_end_matches(".mp4")));
    // Silence all the way is no sound track.
    let pcm = pcm.filter(|p| p.iter().any(|b| *b != 0));
    let r = file::write(&half, shape, packets, pcm).and_then(|()| Ok(std::fs::rename(&half, &path)?));
    if let Err(e) = r {
        let _ = std::fs::remove_file(&half);
        return Err(e);
    }
    let before = (o.at - packets[0].time) as f32 / SECOND as f32;
    let mut secs = (packets[packets.len() - 1].time - packets[0].time) as f32 / SECOND as f32;
    match file::picture(&path, before - 0.5) {
        Ok((img, long)) => {
            secs = long;
            let h = 360 * img.height() / img.width().max(1);
            let small = image::imageops::thumbnail(&img, 640, h * 640 / 360);
            let _ = small.save(path.with_extension("jpg"));
        }
        Err(e) => eprintln!("Küçük resim çıkarılamadı: {e:#}"),
    }
    let bytes = std::fs::metadata(&path)?.len();
    Ok(Clip { file, name: String::new(), at: o.local, map: o.map.clone(), why: o.why, secs, before, bytes, fav: false, sound: pcm.is_some() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(ms: i64, key: bool) -> Packet {
        Packet { time: ms * 10_000, key, data: vec![0; 10].into() }
    }

    #[test]
    fn ring_keeps_whole_groups() {
        let mut r = Ring::default();
        r.push(packet(0, false), 5 * SECOND);
        assert!(r.packets.is_empty()); // nothing can begin with it
        for i in 0..300 {
            r.push(packet(i * 100, i % 10 == 0), 5 * SECOND);
        }
        // 29.9 s in, five seconds back is 24.9: the group from 24 stays.
        assert_eq!((r.packets[0].time, r.packets[0].key), (24 * SECOND, true));
        assert_eq!(r.bytes, r.packets.len() * 10);
        let cut = r.cut(26 * SECOND + 5_000_000, 28 * SECOND);
        assert_eq!((cut[0].time, cut[0].key, cut[cut.len() - 1].time), (26 * SECOND, true, 28 * SECOND));
        // More than there is: everything.
        assert_eq!(r.cut(0, 99 * SECOND).len(), r.packets.len());
        assert!((r.secs() - 5.9).abs() < 0.01);
    }

    fn clip(n: i64, gb: u64, fav: bool) -> Clip {
        Clip { file: format!("{n}.mp4"), name: String::new(), at: n, map: String::new(), why: Why::Tus, secs: 1.0, before: 0.5, bytes: gb, fav, sound: false }
    }

    #[test]
    fn oldest_go_first_but_never_favourites() {
        let all = [clip(5, 4, false), clip(4, 2, false), clip(3, 2, true), clip(2, 1, false), clip(1, 1, false)];
        assert!(over(&all, 10).is_empty());
        assert_eq!(over(&all, 9), ["1.mp4"]);
        assert_eq!(over(&all, 7), ["1.mp4", "2.mp4", "4.mp4"]);
        assert_eq!(over(&all, 0), ["1.mp4", "2.mp4", "4.mp4"]); // the new one stays too
    }

    #[test]
    fn library_only_touches_its_own_files() {
        let dir = std::env::temp_dir().join(format!("poe2-hermes-kayit-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["1.mp4", "2.mp4", "3.mp4", "tatil.mp4"] {
            std::fs::write(dir.join(n), "x").unwrap();
        }
        let mut l = Library::open(dir.clone());
        assert!(l.clips.is_empty());
        for n in 1..=3 {
            l.add(clip(n, 5, false), 10).unwrap();
        }
        assert!(!dir.join("1.mp4").exists() && dir.join("tatil.mp4").exists());
        let mut bad = clip(9, 1, false);
        bad.file = "..\\x.mp4".into();
        l.clips.push(bad);
        l.save().unwrap();
        let back = Library::open(dir.clone());
        assert_eq!(back.clips.iter().map(|c| c.at).collect::<Vec<_>>(), [3, 2]);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn names_and_dates() {
        for (y, m, d) in [(1970, 1, 1), (2024, 2, 29), (2026, 12, 31), (2027, 1, 1)] {
            assert_eq!(date(crate::log::days(y, m, d)), (y, m, d));
        }
        let o = Order { why: Why::Olum, at: 0, local: crate::log::days(2026, 12, 22) * 86400 + 3661, map: "The/Bluff: 2".into() };
        assert_eq!(file_name(&o), "2026-12-22 01.01.01 TheBluff 2 olum.mp4");
        assert!(plain(&file_name(&o)));
    }

    #[test]
    fn size_follows_the_game() {
        assert_eq!(video::output(2560, 1440, Boy::P1080), (1920, 1080));
        assert_eq!(video::output(1280, 720, Boy::P1080), (1280, 720)); // never larger
        assert_eq!(video::output(3440, 1440, Boy::P720), (1720, 720));
        assert_eq!(video::output(5120, 1440, Boy::Oyun), (4096, 1152));
        assert_eq!(video::output(1366, 768, Boy::P720), (1280, 720));
    }

    #[test]
    fn header_out_of_a_key_picture() {
        let d = [0, 0, 0, 1, 0x67, 1, 2, 0, 0, 0, 1, 0x68, 3, 0, 0, 1, 0x65, 9, 9];
        assert_eq!(video::parameter_sets(&d), [0, 0, 0, 1, 0x67, 1, 2, 0, 0, 0, 1, 0x68, 3]);
    }

    #[test]
    fn old_settings_still_load() {
        let s: Settings = serde_json::from_str("{\"acik\":true}").unwrap();
        assert!(s.acik && s.once == 20 && s.olum);
    }
}
