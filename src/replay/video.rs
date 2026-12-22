//! Oyun penceresinin görüntüsü: Windows pencereyi ekran kartında verir, orada küçültülür ve
//! kartın kendi kodlayıcısı H.264'e çevirir. Pikseller belleğe hiç inmez; yalnızca kartta
//! kodlayıcı yoksa yazılımla kodlanır.

use super::{Boy, Settings};
use crate::lang::t;
use anyhow::{anyhow, bail, Context, Result};
use std::mem::ManuallyDrop;
use std::sync::Arc;
use windows::core::{Interface, GUID};
use windows::Foundation::TimeSpan;
use windows::Graphics::Capture::*;
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::GetClientRect;

/// Second in the units Windows counts media in.
pub const SECOND: i64 = 10_000_000;

/// One coded picture; its time is on the clock of `super::now`.
#[derive(Clone, Debug)]
pub struct Packet {
    pub time: i64,
    /// Can be shown without the ones before it.
    pub key: bool,
    pub data: Arc<[u8]>,
}

/// What a file needs to know about the pictures.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Shape {
    pub w: u32,
    pub h: u32,
    pub fps: u32,
    /// SPS and PPS.
    pub header: Vec<u8>,
}

/// Pictures on their way through the encoder at most.
const FLIGHT: usize = 5;
/// A window that stands still is still recorded now and then, so time goes on in the clip.
const STILL: i64 = SECOND / 4;

/// Size of the recording: never larger than the game, even numbers as the coding wants.
pub fn output(w: u32, h: u32, boy: Boy) -> (u32, u32) {
    let most = match boy {
        Boy::P720 => 720,
        Boy::P1080 => 1080,
        Boy::Oyun => 2160,
    };
    let k = (most as f32 / h as f32).min(4096.0 / w as f32).min(1.0);
    let even = |v: u32| (((v as f32 * k / 2.0).round() as u32) * 2).max(16);
    (even(w), even(h))
}

/// Bits per second for a sharp picture of a busy game.
pub fn bitrate(w: u32, h: u32, fps: u32) -> u32 {
    // Twice the pictures need far less than twice the bits.
    let k = if fps > 30 { 0.11 } else { 0.17 };
    ((w * h * fps) as f32 * k) as u32
}

pub struct Camera {
    window: HWND,
    context: ID3D11DeviceContext,
    device: ID3D11Device,
    winrt: IDirect3DDevice,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    source: SizeInt32,
    scaler: Scaler,
    encoder: Encoder,
    /// Client area inside the picture Windows gives.
    crop: RECT,
    pub shape: Shape,
    last: i64,
    next: usize,
    drawn: bool,
    /// Pictures left out because the encoder was behind.
    pub dropped: u32,
}

struct Scaler {
    video: ID3D11VideoDevice,
    context: ID3D11VideoContext1,
    list: ID3D11VideoProcessorEnumerator,
    processor: ID3D11VideoProcessor,
    out: Vec<(ID3D11Texture2D, ID3D11VideoProcessorOutputView)>,
}

fn hd(v: RECT) -> (i32, i32) {
    (v.right - v.left, v.bottom - v.top)
}

/// The client area inside the captured picture, which has the title bar and frame as well.
fn client(window: HWND) -> Result<RECT> {
    let (mut c, mut o, mut all) = (RECT::default(), POINT::default(), RECT::default());
    unsafe {
        GetClientRect(window, &mut c)?;
        ClientToScreen(window, &mut o).ok()?;
        DwmGetWindowAttribute(window, DWMWA_EXTENDED_FRAME_BOUNDS, &mut all as *mut _ as _, size_of::<RECT>() as u32)?;
    }
    let (x, y) = ((o.x - all.left).max(0), (o.y - all.top).max(0));
    Ok(RECT { left: x, top: y, right: x + c.right, bottom: y + c.bottom })
}

impl Camera {
    pub fn new(window: isize, set: &Settings, software: bool) -> Result<Camera> {
        let window = HWND(window as _);
        let crop = client(window)?;
        let (cw, ch) = hd(crop);
        if cw < 64 || ch < 64 {
            bail!("{}", t("oyun penceresi çok küçük", "the game window is too small"));
        }
        // Without a chip for it, coding costs the processor: keep it small.
        let (boy, fps) = if software { (Boy::P720, 30) } else { (set.boy, set.fps.clamp(15, 60)) };
        let (w, h) = output(cw as u32, ch as u32, boy);
        unsafe {
            let (mut device, mut context) = (None, None);
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT | D3D11_CREATE_DEVICE_VIDEO_SUPPORT;
            D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), flags, None, D3D11_SDK_VERSION, Some(&mut device), None, Some(&mut context))
                .context(t("ekran kartı açılamadı", "the graphics card could not be opened"))?;
            let (device, context) = (device.context("D3D11")?, context.context("D3D11")?);
            let _ = device.cast::<ID3D11Multithread>()?.SetMultithreadProtected(true);
            let dxgi: IDXGIDevice = device.cast()?;
            // The game's pictures go first.
            let _ = dxgi.SetGPUThreadPriority(-3);
            let winrt: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)?.cast()?;

            let unable = || t("Windows bu pencereyi kaydettirmiyor", "Windows does not let this window be recorded");
            if !GraphicsCaptureSession::IsSupported().unwrap_or(false) {
                bail!("{}", unable());
            }
            let item: GraphicsCaptureItem = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()?.CreateForWindow(window).with_context(unable)?;
            let source = item.Size()?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&winrt, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, source)?;
            let session = pool.CreateCaptureSession(&item)?;
            // Older Windows knows neither: it draws a yellow frame and copies every picture.
            let _ = session.SetIsBorderRequired(false);
            let _ = session.SetMinUpdateInterval(TimeSpan { Duration: SECOND / fps as i64 * 9 / 10 });
            let _ = session.SetIsCursorCaptureEnabled(true);

            let scaler = Scaler::new(&device, &context, source, (w, h), fps)?;
            let encoder = Encoder::new(&device, &context, (w, h, fps), software)?;
            session.StartCapture()?;
            let shape = Shape { w, h, fps, header: vec![] };
            Ok(Camera { window, context, device, winrt, pool, session, source, scaler, encoder, crop, shape, last: 0, next: 0, drawn: false, dropped: 0 })
        }
    }

    pub fn encoder(&self) -> &str {
        &self.encoder.name
    }

    /// Takes the newest picture, if there is one, and gives back what the encoder has finished.
    pub fn step(&mut self, now: i64) -> Result<Vec<Packet>> {
        let mut newest = None;
        while let Ok(f) = self.pool.TryGetNextFrame() {
            newest = Some(f);
        }
        let mut done = self.encoder.collect()?;
        if let Some(f) = newest {
            let size = f.ContentSize()?;
            if size != self.source {
                // The next picture comes in the new size; the recording keeps its own.
                self.source = size;
                self.pool.Recreate(&self.winrt, DirectXPixelFormat::B8G8R8A8UIntNormalized, 2, size)?;
                self.scaler = unsafe { Scaler::new(&self.device, &self.context, size, (self.shape.w, self.shape.h), self.shape.fps)? };
                self.crop = client(self.window)?;
                (self.next, self.drawn) = (0, false);
            } else {
                let time = f.SystemRelativeTime()?.Duration.max(self.last + 1);
                if self.encoder.free() {
                    self.next = (self.next + 1) % self.scaler.out.len();
                    let access: IDirect3DDxgiInterfaceAccess = f.Surface()?.cast()?;
                    let picture: ID3D11Texture2D = unsafe { access.GetInterface()? };
                    unsafe { self.scaler.draw(&picture, self.crop, (self.shape.w, self.shape.h), self.next)? };
                    self.drawn = true;
                    self.encoder.feed(&self.scaler.out[self.next].0, time)?;
                    self.last = time;
                } else {
                    self.dropped += 1;
                }
            }
            let _ = f.Close();
        } else if self.drawn && now - self.last > STILL && self.encoder.free() {
            self.encoder.feed(&self.scaler.out[self.next].0, now)?;
            self.last = now;
        }
        done.extend(self.encoder.collect()?);
        if self.shape.header.is_empty() {
            if let Some(p) = done.iter().find(|p| p.key) {
                self.shape.header = self.encoder.header().unwrap_or_else(|| parameter_sets(&p.data));
            }
        }
        Ok(done)
    }

    /// The window moved to another size or mode; cheap enough to ask every second.
    pub fn follow(&mut self) {
        if let Ok(c) = client(self.window) {
            self.crop = c;
        }
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

impl Scaler {
    unsafe fn new(device: &ID3D11Device, context: &ID3D11DeviceContext, from: SizeInt32, (w, h): (u32, u32), fps: u32) -> Result<Scaler> {
        let video: ID3D11VideoDevice = device.cast()?;
        let context: ID3D11VideoContext1 = context.cast()?;
        let rate = DXGI_RATIONAL { Numerator: fps, Denominator: 1 };
        let list = video.CreateVideoProcessorEnumerator(&D3D11_VIDEO_PROCESSOR_CONTENT_DESC {
            InputFrameFormat: D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
            InputFrameRate: rate,
            InputWidth: from.Width.max(1) as u32,
            InputHeight: from.Height.max(1) as u32,
            OutputFrameRate: rate,
            OutputWidth: w,
            OutputHeight: h,
            Usage: D3D11_VIDEO_USAGE_OPTIMAL_SPEED,
        })?;
        let processor = video.CreateVideoProcessor(&list, 0)?;
        context.VideoProcessorSetStreamAutoProcessingMode(&processor, 0, false);
        context.VideoProcessorSetStreamColorSpace1(&processor, 0, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709);
        context.VideoProcessorSetOutputColorSpace1(&processor, DXGI_COLOR_SPACE_YCBCR_STUDIO_G22_LEFT_P709);
        let mut out = vec![];
        for _ in 0..FLIGHT + 2 {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_NV12,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: (D3D11_BIND_RENDER_TARGET.0 | D3D11_BIND_VIDEO_ENCODER.0) as u32,
                ..Default::default()
            };
            let mut tex = None;
            if device.CreateTexture2D(&desc, None, Some(&mut tex)).is_err() {
                let plain = D3D11_TEXTURE2D_DESC { BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32, ..desc };
                device.CreateTexture2D(&plain, None, Some(&mut tex))?;
            }
            let tex = tex.context("NV12")?;
            let how = D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC { ViewDimension: D3D11_VPOV_DIMENSION_TEXTURE2D, ..Default::default() };
            let mut view = None;
            video.CreateVideoProcessorOutputView(&tex, &list, &how, Some(&mut view))?;
            out.push((tex, view.context("NV12")?));
        }
        Ok(Scaler { video, context, list, processor, out })
    }

    unsafe fn draw(&self, picture: &ID3D11Texture2D, crop: RECT, (w, h): (u32, u32), to: usize) -> Result<()> {
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        picture.GetDesc(&mut desc);
        let crop = RECT { left: crop.left, top: crop.top, right: crop.right.min(desc.Width as i32), bottom: crop.bottom.min(desc.Height as i32) };
        let (cw, ch) = hd(crop);
        if cw <= 0 || ch <= 0 {
            return Ok(());
        }
        // If the game changed its shape meanwhile, keep it whole with black beside it.
        let k = (w as f32 / cw as f32).min(h as f32 / ch as f32);
        let (dw, dh) = (((cw as f32 * k).round() as i32).min(w as i32), ((ch as f32 * k).round() as i32).min(h as i32));
        let (x, y) = ((w as i32 - dw) / 2, (h as i32 - dh) / 2);
        let how = D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC { FourCC: 0, ViewDimension: D3D11_VPIV_DIMENSION_TEXTURE2D, ..Default::default() };
        let mut view = None;
        self.video.CreateVideoProcessorInputView(picture, &self.list, &how, Some(&mut view))?;
        self.context.VideoProcessorSetStreamSourceRect(&self.processor, 0, true, Some(&crop));
        self.context.VideoProcessorSetStreamDestRect(&self.processor, 0, true, Some(&RECT { left: x, top: y, right: x + dw, bottom: y + dh }));
        let mut stream = D3D11_VIDEO_PROCESSOR_STREAM { Enable: true.into(), pInputSurface: ManuallyDrop::new(view), ..Default::default() };
        let r = self.context.VideoProcessorBlt(&self.processor, &self.out[to].1, 0, std::slice::from_ref(&stream));
        ManuallyDrop::drop(&mut stream.pInputSurface);
        Ok(r?)
    }
}

// ---- the encoder ----

struct Encoder {
    mft: IMFTransform,
    /// Set for encoders on the graphics card, which tell when they want or have something.
    events: Option<IMFMediaEventGenerator>,
    wants: usize,
    flight: usize,
    /// The encoder brings the memory for its results.
    brings: bool,
    room: u32,
    /// For coding in software: a copy the processor can read.
    copy: Option<(ID3D11DeviceContext, ID3D11Texture2D)>,
    /// Asks for a picture that stands alone every second; clips can only begin there.
    api: Option<ICodecAPI>,
    asked: i64,
    size: (u32, u32),
    name: String,
    _manager: Option<IMFDXGIDeviceManager>,
}

fn pair(a: u32, b: u32) -> u64 {
    (a as u64) << 32 | b as u64
}

/// The colours all our pictures are in.
unsafe fn describe(m: &IMFMediaType, (w, h, fps): (u32, u32, u32)) -> Result<()> {
    m.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
    m.SetUINT64(&MF_MT_FRAME_SIZE, pair(w, h))?;
    m.SetUINT64(&MF_MT_FRAME_RATE, pair(fps, 1))?;
    m.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pair(1, 1))?;
    m.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
    m.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32)?;
    m.SetUINT32(&MF_MT_VIDEO_PRIMARIES, MFVideoPrimaries_BT709.0 as u32)?;
    m.SetUINT32(&MF_MT_TRANSFER_FUNCTION, MFVideoTransFunc_709.0 as u32)?;
    m.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32)?;
    Ok(())
}

pub unsafe fn h264(shape: &Shape) -> Result<IMFMediaType> {
    let m = MFCreateMediaType()?;
    describe(&m, (shape.w, shape.h, shape.fps))?;
    m.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264)?;
    m.SetUINT32(&MF_MT_AVG_BITRATE, bitrate(shape.w, shape.h, shape.fps))?;
    m.SetUINT32(&MF_MT_MAX_KEYFRAME_SPACING, shape.fps)?;
    m.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_High.0 as u32)?;
    if !shape.header.is_empty() {
        m.SetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &shape.header)?;
    }
    Ok(m)
}

impl Encoder {
    unsafe fn candidates(software: bool) -> Result<Vec<IMFActivate>> {
        let input = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_NV12 };
        let output = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_H264 };
        let kind = if software { MFT_ENUM_FLAG_SYNCMFT } else { MFT_ENUM_FLAG_HARDWARE };
        let (mut list, mut n) = (std::ptr::null_mut(), 0);
        MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER, kind | MFT_ENUM_FLAG_SORTANDFILTER, Some(&input), Some(&output), &mut list, &mut n)?;
        if list.is_null() {
            return Ok(vec![]);
        }
        let all = (0..n as usize).filter_map(|i| (*list.add(i)).take()).collect();
        CoTaskMemFree(Some(list as _));
        Ok(all)
    }

    unsafe fn new(device: &ID3D11Device, context: &ID3D11DeviceContext, shape: (u32, u32, u32), software: bool) -> Result<Encoder> {
        // With two cards in the machine the list may start with the wrong one, which refuses our device.
        let mut why = anyhow!("{}", t("bu bilgisayarda H.264 kodlayıcı yok", "this computer has no H.264 encoder"));
        for a in Self::candidates(software)? {
            match Self::open(&a, device, context, shape, software) {
                Ok(e) => return Ok(e),
                Err(e) => why = e.context(t("kodlayıcı açılamadı", "the encoder could not be opened")),
            }
            let _ = a.ShutdownObject();
        }
        Err(why)
    }

    unsafe fn open(a: &IMFActivate, device: &ID3D11Device, context: &ID3D11DeviceContext, shape: (u32, u32, u32), software: bool) -> Result<Encoder> {
        let (w, h, fps) = shape;
        let mft: IMFTransform = a.ActivateObject()?;
        let (mut p, mut n) = (windows::core::PWSTR::null(), 0);
        let mut name = String::new();
        if a.GetAllocatedString(&MFT_FRIENDLY_NAME_Attribute, &mut p, &mut n).is_ok() {
            name = p.to_string().unwrap_or_default();
            CoTaskMemFree(Some(p.0 as _));
        }
        let (mut events, mut manager) = (None, None);
        if !software {
            mft.GetAttributes()?.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1)?;
            let mut token = 0;
            MFCreateDXGIDeviceManager(&mut token, &mut manager)?;
            let m = manager.as_ref().context("DXGI")?;
            m.ResetDevice(device, token)?;
            mft.ProcessMessage(MFT_MESSAGE_SET_D3D_MANAGER, m.as_raw() as usize)?;
            events = Some(mft.cast()?);
        }
        let rate = bitrate(w, h, fps);
        let api = mft.cast::<ICodecAPI>().ok();
        if let Some(api) = &api {
            // Not every encoder knows every wish.
            let set = |g: &GUID, v: VARIANT| {
                let _ = api.SetValue(g, &v);
            };
            set(&CODECAPI_AVEncCommonRateControlMode, (eAVEncCommonRateControlMode_PeakConstrainedVBR.0 as u32).into());
            set(&CODECAPI_AVEncCommonMeanBitRate, rate.into());
            set(&CODECAPI_AVEncCommonMaxBitRate, (rate / 2 * 3).into());
            set(&CODECAPI_AVEncMPVGOPSize, fps.into());
            set(&CODECAPI_AVEncMPVDefaultBPictureCount, 0u32.into());
            set(&CODECAPI_AVLowLatencyMode, true.into());
        }
        let out = h264(&Shape { w, h, fps, header: vec![] })?;
        mft.SetOutputType(0, &out, 0)?;
        let input = MFCreateMediaType()?;
        describe(&input, shape)?;
        input.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12)?;
        mft.SetInputType(0, &input, 0)?;
        let info = mft.GetOutputStreamInfo(0)?;
        let brings = info.dwFlags & (MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 | MFT_OUTPUT_STREAM_CAN_PROVIDE_SAMPLES.0) as u32 != 0;
        let copy = if software {
            let desc = D3D11_TEXTURE2D_DESC {
                Width: w,
                Height: h,
                MipLevels: 1,
                ArraySize: 1,
                Format: DXGI_FORMAT_NV12,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Usage: D3D11_USAGE_STAGING,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                ..Default::default()
            };
            let mut tex = None;
            device.CreateTexture2D(&desc, None, Some(&mut tex))?;
            Some((context.clone(), tex.context("NV12")?))
        } else {
            None
        };
        mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0)?;
        mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0)?;
        let room = info.cbSize.max(w * h * 2);
        Ok(Encoder { mft, events, wants: 0, flight: 0, brings, room, copy, api, asked: 0, size: (w, h), name, _manager: manager })
    }

    fn free(&self) -> bool {
        self.flight < FLIGHT && (self.events.is_none() || self.wants > 0)
    }

    fn header(&self) -> Option<Vec<u8>> {
        unsafe {
            let m = self.mft.GetOutputCurrentType(0).ok()?;
            let mut b = vec![0; m.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER).ok()? as usize];
            m.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut b, None).ok()?;
            (!b.is_empty()).then_some(b)
        }
    }

    fn feed(&mut self, tex: &ID3D11Texture2D, time: i64) -> Result<()> {
        if time - self.asked >= SECOND {
            self.asked = time;
            if let Some(api) = &self.api {
                let _ = unsafe { api.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &1u32.into()) };
            }
        }
        unsafe {
            let (w, h) = (self.size.0 as usize, self.size.1 as usize);
            let bytes = (w * h * 3 / 2) as u32;
            let buffer = match &self.copy {
                None => MFCreateDXGISurfaceBuffer(&ID3D11Texture2D::IID, tex, 0, false)?,
                Some((context, copy)) => {
                    let b = MFCreateMemoryBuffer(bytes)?;
                    context.CopyResource(copy, tex);
                    let mut map = D3D11_MAPPED_SUBRESOURCE::default();
                    context.Map(copy, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
                    let mut to = std::ptr::null_mut();
                    b.Lock(&mut to, None, None)?;
                    for y in 0..h * 3 / 2 {
                        std::ptr::copy_nonoverlapping((map.pData as *const u8).add(y * map.RowPitch as usize), to.add(y * w), w);
                    }
                    b.Unlock()?;
                    context.Unmap(copy, 0);
                    b
                }
            };
            buffer.SetCurrentLength(bytes)?;
            let s = MFCreateSample()?;
            s.AddBuffer(&buffer)?;
            s.SetSampleTime(time)?;
            s.SetSampleDuration(SECOND / 30)?;
            self.mft.ProcessInput(0, &s, 0)?;
        }
        self.flight += 1;
        self.wants = self.wants.saturating_sub(1);
        Ok(())
    }

    /// Everything finished so far.
    fn collect(&mut self) -> Result<Vec<Packet>> {
        let mut done = vec![];
        let Some(events) = self.events.clone() else {
            while let Some(p) = self.take()? {
                done.extend(p);
            }
            return Ok(done);
        };
        loop {
            let e = match unsafe { events.GetEvent(MF_EVENT_FLAG_NO_WAIT) } {
                Ok(e) => e,
                Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => return Ok(done),
                Err(e) => return Err(e.into()),
            };
            let kind = unsafe { e.GetType()? } as i32;
            if kind == METransformNeedInput.0 {
                self.wants += 1;
            } else if kind == METransformHaveOutput.0 {
                done.extend(self.take()?.flatten());
            } else if kind == MEError.0 {
                unsafe { e.GetStatus()?.ok()? };
            }
        }
    }

    /// One result: `None` if there is none yet, `Some(None)` if only the format changed.
    fn take(&mut self) -> Result<Option<Option<Packet>>> {
        unsafe {
            let own = if self.brings {
                None
            } else {
                let s = MFCreateSample()?;
                s.AddBuffer(&MFCreateMemoryBuffer(self.room)?)?;
                Some(s)
            };
            let mut out = [MFT_OUTPUT_DATA_BUFFER { pSample: ManuallyDrop::new(own), ..Default::default() }];
            let mut status = 0;
            let r = self.mft.ProcessOutput(0, &mut out, &mut status);
            let sample = ManuallyDrop::take(&mut out[0].pSample);
            drop(ManuallyDrop::take(&mut out[0].pEvents));
            match r {
                Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
                Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                    self.mft.SetOutputType(0, &self.mft.GetOutputAvailableType(0, 0)?, 0)?;
                    return Ok(Some(None));
                }
                r => r?,
            }
            self.flight = self.flight.saturating_sub(1);
            let Some(s) = sample else { return Ok(Some(None)) };
            let key = s.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0;
            let time = s.GetSampleTime()?;
            let b = s.ConvertToContiguousBuffer()?;
            let (mut p, mut len) = (std::ptr::null_mut(), 0);
            b.Lock(&mut p, None, Some(&mut len))?;
            let data: Arc<[u8]> = std::slice::from_raw_parts(p, len as usize).into();
            b.Unlock()?;
            Ok(Some(Some(Packet { time, key, data })))
        }
    }
}

impl Drop for Encoder {
    fn drop(&mut self) {
        unsafe {
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0);
            let _ = self.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
            if let Ok(s) = self.mft.cast::<IMFShutdown>() {
                let _ = s.Shutdown();
            }
        }
    }
}

/// SPS and PPS out of a key picture, for encoders that do not name them.
pub fn parameter_sets(data: &[u8]) -> Vec<u8> {
    let starts: Vec<usize> = (0..data.len().saturating_sub(3)).filter(|&i| data[i..i + 3] == [0, 0, 1]).collect();
    let mut out = vec![];
    for (n, &s) in starts.iter().enumerate() {
        let mut end = starts.get(n + 1).copied().unwrap_or(data.len());
        while n + 1 < starts.len() && end > s + 4 && data[end - 1] == 0 {
            end -= 1;
        }
        if matches!(data[s + 3] & 0x1f, 7 | 8) {
            out.extend([0, 0, 0, 1]);
            out.extend(&data[s + 3..end]);
        }
    }
    out
}
