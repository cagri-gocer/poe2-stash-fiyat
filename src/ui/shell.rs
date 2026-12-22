//! Uygulamanın kendi penceresi: stash'in yanında durur, istenirse oyunun üstünde kalır.
//! Oyun üstü katmanlardan ayrı bir iş parçacığında çalışır.

use super::raster::{Canvas, Raster};
use super::{kit, Ui};
use crate::app::App;
use crate::capture;
use crate::layout::Screen;
use anyhow::{Context as _, Result};
use egui::{OutputCommand, ViewportId};
use std::sync::atomic::{AtomicBool, AtomicIsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows_sys::w;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;
use winit::application::ApplicationHandler;
use winit::dpi::{PhysicalPosition, PhysicalSize};
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::platform::windows::{EventLoopBuilderExtWindows, WindowAttributesExtWindows};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Icon, Window, WindowId};

/// How often the program's state is looked at for changes.
const POLL: Duration = Duration::from_millis(400);

#[derive(Default)]
struct Shared {
    window: AtomicIsize,
    closed: AtomicBool,
}

/// What the overlay loop knows about the window.
pub struct Handle {
    shared: Arc<Shared>,
    topmost: Option<bool>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Status {
    Open { focused: bool },
    Closed,
}

/// The window, also when another copy of the program owns it.
fn window() -> Option<HWND> {
    let h = unsafe { FindWindowW(w!("StashFiyatPencere"), w!("Stash Fiyat")) };
    (!h.is_null()).then_some(h)
}

/// Brings the window to the front; `false` if there is none.
pub fn front() -> bool {
    let Some(h) = window() else { return false };
    unsafe {
        if IsIconic(h) != 0 {
            ShowWindow(h, SW_RESTORE);
        }
        SetForegroundWindow(h);
    }
    true
}

/// Space to the right of the stash panel, so the stash stays readable next to the window.
fn place(game: &Screen) -> Screen {
    let (panel, gap) = (game.panel(), 24);
    let left = panel.x + panel.w + gap;
    let free = game.x + game.w - gap - left;
    let (left, free) = if free >= 720 { (left, free) } else { (game.x + gap, game.w - 2 * gap) };
    let (w, h) = (free.min(1100), game.h * 84 / 100);
    Screen { x: left + (free - w) / 2, y: game.y + (game.h - h) / 2, w, h }
}

/// Where the window was when it was last closed, as long as its title bar can still be reached there.
fn last_place(file: &std::path::Path, screens: &[Screen]) -> Option<Screen> {
    let [x, y, w, h]: [i32; 4] = serde_json::from_slice(&std::fs::read(file).ok()?).ok()?;
    let grip = (x + w / 2, y + 10);
    let on = screens.iter().find(|s| grip.0 >= s.x && grip.0 < s.x + s.w && grip.1 >= s.y && grip.1 < s.y + s.h - 40)?;
    // The screen may have become smaller since.
    let (w, h) = (w.min(on.w), h.min(on.h - 80));
    let (x, y) = (x.clamp(on.x - 8, (on.x + on.w - w).max(on.x)), y.clamp(on.y, (on.y + on.h - h - 80).max(on.y)));
    (w >= 480 && h >= 420).then_some(Screen { x, y, w, h })
}

/// Opens the window next to where the stash is.
pub fn open(app: Arc<App>, beside: &Screen, quiet: bool) -> Handle {
    let shared = Arc::new(Shared::default());
    let (mine, at) = (shared.clone(), place(beside));
    std::thread::spawn(move || {
        let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(app, at, &mine, quiet)));
        match r {
            Ok(Ok(())) => {}
            Ok(Err(e)) => crate::window::alert(&tf!("Pencere açılamadı: {e:#}", "The window could not be opened: {e:#}")),
            Err(_) => crate::window::alert(crate::lang::t("Pencerede beklenmedik bir hata oldu. Programı yeniden aç.", "Something unexpected went wrong in the window. Please start the program again.")),
        }
        mine.closed.store(true, Ordering::SeqCst);
    });
    Handle { shared, topmost: None }
}

impl Handle {
    /// Runs on every timer tick; keeps the window above the game if wanted.
    pub fn tick(&mut self, topmost: bool) -> Status {
        if self.shared.closed.load(Ordering::SeqCst) {
            return Status::Closed;
        }
        let h = self.shared.window.load(Ordering::SeqCst) as HWND;
        if h.is_null() {
            return Status::Open { focused: false };
        }
        if self.topmost != Some(topmost) {
            let layer = if topmost { HWND_TOPMOST } else { HWND_NOTOPMOST };
            unsafe { SetWindowPos(h, layer, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE) };
            self.topmost = Some(topmost);
        }
        Status::Open { focused: unsafe { GetForegroundWindow() } == h }
    }
}

struct Shell {
    ui: Ui,
    at: Screen,
    /// Start in the taskbar.
    quiet: bool,
    shared: Arc<Shared>,
    proxy: EventLoopProxy<Duration>,
    open: Option<Opened>,
    raster: Raster,
    canvas: Canvas,
    /// When egui wants the next frame, and when the state is looked at next.
    redraw: Option<Instant>,
    poll: Instant,
}

struct Opened {
    window: Arc<Window>,
    input: egui_winit::State,
    shown: bool,
}

fn run(app: Arc<App>, at: Screen, shared: &Arc<Shared>, quiet: bool) -> Result<()> {
    let events = EventLoop::<Duration>::with_user_event().with_any_thread(true).with_dpi_aware(false).build()?;
    let mut shell = Shell {
        ui: Ui::new(app),
        at,
        quiet,
        shared: shared.clone(),
        proxy: events.create_proxy(),
        open: None,
        raster: Raster::default(),
        canvas: Canvas::default(),
        redraw: None,
        poll: Instant::now(),
    };
    events.run_app(&mut shell).context("pencere döngüsü")
}

impl ApplicationHandler<Duration> for Shell {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.open.is_some() {
            return;
        }
        let screens = el.available_monitors().map(|m| (m.position(), m.size()));
        let screens: Vec<Screen> = screens.map(|(p, s)| Screen { x: p.x, y: p.y, w: s.width as i32, h: s.height as i32 }).collect();
        if let Some(at) = last_place(&self.ui.app.cfg.cache("yer.json"), &screens) {
            self.at = at;
        }
        let icon = kit::app_icon(64).and_then(|(px, s)| Icon::from_rgba(px, s, s).ok());
        let attrs = Window::default_attributes()
            .with_title("Stash Fiyat")
            .with_class_name("StashFiyatPencere")
            .with_window_icon(icon.clone())
            .with_taskbar_icon(icon)
            .with_theme(Some(winit::window::Theme::Dark))
            .with_position(PhysicalPosition::new(self.at.x, self.at.y))
            .with_inner_size(PhysicalSize::new(self.at.w.max(400) as u32, self.at.h.max(300) as u32))
            .with_min_inner_size(PhysicalSize::new(480u32, 420u32))
            .with_visible(false);
        let Ok(window) = el.create_window(attrs) else {
            eprintln!("pencere oluşturulamadı");
            return el.exit();
        };
        let window = Arc::new(window);
        if let Ok(RawWindowHandle::Win32(h)) = window.window_handle().map(|h| h.as_raw()) {
            self.shared.window.store(h.hwnd.get(), Ordering::SeqCst);
        }
        let proxy = self.proxy.clone();
        self.ui.ctx.set_request_repaint_callback(move |r| {
            let _ = proxy.send_event(r.delay);
        });
        let scale = Some(window.scale_factor() as f32);
        let input = egui_winit::State::new(self.ui.ctx.clone(), ViewportId::ROOT, &*window, scale, None, Some(8192));
        self.open = Some(Opened { window, input, shown: false });
        self.draw();
    }

    fn user_event(&mut self, _: &ActiveEventLoop, delay: Duration) {
        let at = Instant::now().checked_add(delay);
        self.redraw = match (self.redraw, at) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        let Some(o) = &mut self.open else { return };
        match &event {
            WindowEvent::CloseRequested => {
                self.ui.closing();
                let normal = !o.window.is_maximized() && o.window.is_minimized() != Some(true);
                if let (true, Ok(p)) = (normal, o.window.outer_position()) {
                    let s = o.window.inner_size();
                    let _ = std::fs::write(self.ui.app.cfg.cache("yer.json"), format!("[{},{},{},{}]", p.x, p.y, s.width, s.height));
                }
                return el.exit();
            }
            WindowEvent::RedrawRequested => return self.draw(),
            // egui keeps its own clipboard, so it gets the real one just before it may paste.
            WindowEvent::KeyboardInput { event: k, .. } if k.state == ElementState::Pressed => {
                if let Some(t) = o.input.egui_input().modifiers.any().then(capture::read_text).flatten() {
                    o.input.set_clipboard_text(t);
                }
            }
            _ => {}
        }
        let r = o.input.on_window_event(&o.window, &event);
        if matches!(event, WindowEvent::Resized(_)) {
            self.draw();
        } else if r.repaint {
            o.window.request_redraw();
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        let now = Instant::now();
        if now >= self.poll {
            self.poll = now + POLL;
            if self.ui.refresh() {
                self.redraw = Some(now);
            }
        }
        if self.redraw.is_some_and(|t| t <= now) {
            self.redraw = None;
            if let Some(o) = &self.open {
                o.window.request_redraw();
            }
        }
        el.set_control_flow(ControlFlow::WaitUntil(self.redraw.map_or(self.poll, |t| t.min(self.poll))));
    }
}

impl Shell {
    fn draw(&mut self) {
        let Some(o) = &mut self.open else { return };
        let size = o.window.inner_size();
        if size.width == 0 || size.height == 0 {
            return;
        }
        let raw = o.input.take_egui_input(&o.window);
        let mut out = self.ui.frame(raw);
        for c in std::mem::take(&mut out.platform_output.commands) {
            if let OutputCommand::CopyText(t) = c {
                capture::write_text(&t);
            }
        }
        o.input.handle_platform_output(&o.window, out.platform_output);
        self.raster.update(&out.textures_delta);
        let k = out.pixels_per_point;
        let prims = self.ui.ctx.tessellate(out.shapes, k);
        self.raster.paint(&prims, k, (size.width as usize, size.height as usize), kit::VOID, &mut self.canvas);
        self.raster.free(&out.textures_delta);
        present(self.shared.window.load(Ordering::SeqCst) as HWND, &self.canvas);
        if !o.shown {
            o.shown = true;
            if self.quiet {
                // To the taskbar without taking the keyboard from the game.
                unsafe { ShowWindow(self.shared.window.load(Ordering::SeqCst) as HWND, SW_SHOWMINNOACTIVE) };
                return;
            }
            o.window.set_visible(true);
            o.window.focus_window();
            present(self.shared.window.load(Ordering::SeqCst) as HWND, &self.canvas);
        }
    }
}

fn present(h: HWND, c: &Canvas) {
    unsafe {
        let dc = GetDC(h);
        if dc.is_null() {
            return;
        }
        let mut info: BITMAPINFO = std::mem::zeroed();
        info.bmiHeader = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: c.w as i32,
            biHeight: -(c.h as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..std::mem::zeroed()
        };
        let (w, h2) = (c.w as i32, c.h as i32);
        SetDIBitsToDevice(dc, 0, 0, w as u32, h2 as u32, 0, 0, 0, h2 as u32, c.px.as_ptr() as _, &info, DIB_RGB_COLORS);
        ReleaseDC(h, dc);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn returns_to_a_place_that_still_exists() {
        let f = std::env::temp_dir().join(format!("stash-fiyat-yer-{}.json", std::process::id()));
        let one = [Screen { x: 0, y: 0, w: 1920, h: 1080 }];
        let at = |t: &str| {
            std::fs::write(&f, t).unwrap();
            last_place(&f, &one).map(|s| (s.x, s.w))
        };
        assert_eq!(at("[-200,50,1000,700]"), Some((-8, 1000)));
        // On a monitor that is gone, below the screen, too small, broken.
        for t in ["[2000,50,1000,700]", "[100,1060,1000,700]", "[100,50,90,700]", "{}"] {
            assert_eq!(at(t), None, "{t}");
        }
        std::fs::remove_file(f).unwrap();
    }

    #[test]
    fn sits_beside_the_stash() {
        let qhd = Screen { x: 0, y: 0, w: 2560, h: 1440 };
        let (p, panel) = (place(&qhd), qhd.panel());
        assert!(p.x >= panel.x + panel.w && p.x + p.w <= 2560 && p.y > 0 && p.y + p.h < 1440);
        let small = place(&Screen { x: 100, y: 0, w: 1280, h: 1024 });
        assert!(small.x >= 100 && small.x + small.w <= 1380);
    }
}
