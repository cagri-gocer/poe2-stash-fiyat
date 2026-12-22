//! Oyunun kendi sesi: yalnızca oyun sürecinin çıkardığı ses alınır, Discord ya da müzik karışmaz.
//! Windows 10 2004 ve sonrası ister; olmazsa kayıt sessiz kalır.

use super::video::SECOND;
use anyhow::{Context, Result};
use std::collections::VecDeque;
use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::core::{implement, IUnknown, Interface, Ref, HRESULT};
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::StructuredStorage::*;
use windows::Win32::System::Com::{IAgileObject, IAgileObject_Impl, BLOB};
use windows::Win32::System::Variant::VT_BLOB;

pub const RATE: u32 = 48_000;
/// Two channels of 16 bits.
pub const FRAME: usize = 4;

/// Sound as it came, each piece with the time of its first sample.
#[derive(Default)]
pub struct Tape(pub VecDeque<(i64, Vec<u8>)>);

impl Tape {
    pub fn push(&mut self, time: i64, data: Vec<u8>, keep: i64) {
        self.0.push_back((time, data));
        while self.0.front().is_some_and(|f| f.0 < time - keep) {
            self.0.pop_front();
        }
    }

    /// The sound between two times without gaps: where nothing played there is silence.
    pub fn cut(&self, from: i64, to: i64) -> Vec<u8> {
        let place = |t: i64| ((t - from) as f64 * RATE as f64 / SECOND as f64).round() as i64;
        let len = place(to).max(0) as usize;
        let mut out = vec![0u8; len * FRAME];
        let mut next: Option<i64> = None;
        for (time, data) in &self.0 {
            let mut at = place(*time);
            // The times shake a little; pieces that belong together stay together.
            if let Some(n) = next.filter(|n| (n - at).abs() < RATE as i64 / 50) {
                at = n;
            }
            let n = (data.len() / FRAME) as i64;
            next = Some(at + n);
            let (a, b) = (at.clamp(0, len as i64), (at + n).clamp(0, len as i64));
            if a < b {
                let from = (a - at) as usize * FRAME;
                let bytes = (b - a) as usize * FRAME;
                out[a as usize * FRAME..][..bytes].copy_from_slice(&data[from..from + bytes]);
            }
        }
        out
    }
}

pub struct Sound {
    pub tape: Arc<Mutex<Tape>>,
    stop: Arc<AtomicBool>,
    /// Cleared if the sound broke off.
    pub works: Arc<AtomicBool>,
}

#[implement(IActivateAudioInterfaceCompletionHandler, IAgileObject)]
struct Ready(Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Ready_Impl {
    fn ActivateCompleted(&self, _: Ref<IActivateAudioInterfaceAsyncOperation>) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}
impl IAgileObject_Impl for Ready_Impl {}

unsafe fn open(pid: u32) -> Result<(IAudioClient, IAudioCaptureClient)> {
    let mut wish = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS { TargetProcessId: pid, ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE },
        },
    };
    // Never dropped: the blob belongs to `wish`, not to the variant.
    let params = ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                Anonymous: PROPVARIANT_0_0_0 { blob: BLOB { cbSize: size_of_val(&wish) as u32, pBlobData: &mut wish as *mut _ as _ } },
                ..Default::default()
            }),
        },
    });
    let (tx, rx) = channel();
    let ready: IActivateAudioInterfaceCompletionHandler = Ready(tx).into();
    let op = ActivateAudioInterfaceAsync(VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, &IAudioClient::IID, Some(&*params), &ready)?;
    rx.recv_timeout(Duration::from_secs(5)).context("ses")?;
    let (mut hr, mut got) = (HRESULT(0), None::<IUnknown>);
    op.GetActivateResult(&mut hr, &mut got)?;
    hr.ok()?;
    let client: IAudioClient = got.context("ses")?.cast()?;
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 2,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * FRAME as u32,
        nBlockAlign: FRAME as u16,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, SECOND, 0, &format, None)?;
    let capture = client.GetService()?;
    client.Start()?;
    Ok((client, capture))
}

impl Sound {
    /// Starts taking the sound of one program; keeps `keep` of it.
    pub fn start(pid: u32, keep: i64) -> Result<Sound> {
        let s = Sound { tape: Default::default(), stop: Default::default(), works: Arc::new(AtomicBool::new(true)) };
        let (tape, stop, works) = (s.tape.clone(), s.stop.clone(), s.works.clone());
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            super::quiet_thread();
            let (client, capture) = match unsafe { open(pid) } {
                Ok(x) => x,
                Err(e) => return drop(tx.send(Err(e))),
            };
            let _ = tx.send(Ok(()));
            while !stop.load(Ordering::Relaxed) {
                if let Err(e) = unsafe { drain(&capture, &tape, keep) } {
                    eprintln!("Ses kesildi: {e:#}");
                    works.store(false, Ordering::Relaxed);
                    break;
                }
                std::thread::sleep(Duration::from_millis(60));
            }
            let _ = unsafe { client.Stop() };
        });
        rx.recv_timeout(Duration::from_secs(8)).context("ses")??;
        Ok(s)
    }
}

unsafe fn drain(capture: &IAudioCaptureClient, tape: &Mutex<Tape>, keep: i64) -> Result<()> {
    while capture.GetNextPacketSize()? > 0 {
        let (mut p, mut n, mut flags, mut time) = (std::ptr::null_mut(), 0, 0, 0);
        capture.GetBuffer(&mut p, &mut n, &mut flags, None, Some(&mut time))?;
        let bytes = n as usize * FRAME;
        let silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
        if !silent && !p.is_null() {
            let data = std::slice::from_raw_parts(p, bytes).to_vec();
            let time = if time == 0 { super::now() - n as i64 * SECOND / RATE as i64 } else { time as i64 };
            tape.lock().unwrap_or_else(|e| e.into_inner()).push(time, data, keep);
        }
        capture.ReleaseBuffer(n)?;
    }
    Ok(())
}

impl Drop for Sound {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sound_lands_at_its_time() {
        let mut t = Tape::default();
        let ten_ms = |v: u8| vec![v; 480 * FRAME];
        t.push(SECOND, ten_ms(1), 60 * SECOND);
        // A millisecond late: still follows without a gap.
        t.push(SECOND + 110_000, ten_ms(2), 60 * SECOND);
        t.push(2 * SECOND, ten_ms(3), 60 * SECOND);
        let cut = t.cut(SECOND / 2, 3 * SECOND);
        assert_eq!(cut.len(), 120_000 * FRAME);
        let at = |ms: usize| cut[ms * 48 * FRAME];
        assert_eq!((at(499), at(500), at(509), at(510), at(519), at(520)), (0, 1, 1, 2, 2, 0));
        assert_eq!((at(1500), at(1510)), (3, 0));
        // Cut in the middle of a piece.
        assert_eq!(t.cut(SECOND + 50_000, SECOND + 60_000), vec![1; 48 * FRAME]);
        t.push(100 * SECOND, ten_ms(4), 60 * SECOND);
        assert_eq!(t.0.len(), 1);
    }
}
