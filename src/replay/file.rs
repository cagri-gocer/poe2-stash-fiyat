//! Kodlanmış görüntüleri yeniden kodlamadan .mp4 dosyasına yazar ve küçük resmini çıkarır.

use super::sound::{FRAME, RATE};
use super::video::{h264, Packet, Shape, SECOND};
use anyhow::{Context, Result};
use std::path::Path;
use windows::core::HSTRING;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;

unsafe fn sample(data: &[u8], time: i64, long: i64) -> Result<IMFSample> {
    let b = MFCreateMemoryBuffer(data.len() as u32)?;
    let mut to = std::ptr::null_mut();
    b.Lock(&mut to, None, None)?;
    std::ptr::copy_nonoverlapping(data.as_ptr(), to, data.len());
    b.Unlock()?;
    b.SetCurrentLength(data.len() as u32)?;
    let s = MFCreateSample()?;
    s.AddBuffer(&b)?;
    s.SetSampleTime(time)?;
    s.SetSampleDuration(long)?;
    Ok(s)
}

unsafe fn audio(kind: &windows::core::GUID) -> Result<IMFMediaType> {
    let m = MFCreateMediaType()?;
    m.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
    m.SetGUID(&MF_MT_SUBTYPE, kind)?;
    m.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
    m.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, RATE)?;
    m.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 2)?;
    Ok(m)
}

/// Writes the pictures, the first of which must stand alone, and the sound that goes with them.
pub fn write(path: &Path, shape: &Shape, packets: &[Packet], pcm: Option<&[u8]>) -> Result<()> {
    let start = packets.first().context("boş kayıt")?.time;
    unsafe {
        let mut how = None;
        MFCreateAttributes(&mut how, 2)?;
        let how = how.context("MF")?;
        how.SetGUID(&MF_TRANSCODE_CONTAINERTYPE, &MFTranscodeContainerType_MPEG4)?;
        how.SetUINT32(&MF_SINK_WRITER_DISABLE_THROTTLING, 1)?;
        let w = MFCreateSinkWriterFromURL(&HSTRING::from(path), None, &how)?;
        let video = w.AddStream(&h264(shape)?)?;
        w.SetInputMediaType(video, &h264(shape)?, None)?;
        let mut sound = None;
        if let Some(pcm) = pcm {
            let aac = audio(&MFAudioFormat_AAC)?;
            aac.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 20_000)?;
            let i = w.AddStream(&aac)?;
            let raw = audio(&MFAudioFormat_PCM)?;
            raw.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, FRAME as u32)?;
            raw.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, RATE * FRAME as u32)?;
            w.SetInputMediaType(i, &raw, None)?;
            sound = Some((i, pcm));
        }
        w.BeginWriting()?;
        // A quarter of a second of sound at a time, beside the pictures of that moment.
        let piece = RATE as usize / 4 * FRAME;
        let mut heard = 0;
        for (n, p) in packets.iter().enumerate() {
            let time = p.time - start;
            let next = packets.get(n + 1).map_or(p.time + SECOND / shape.fps as i64, |x| x.time);
            if let Some((i, pcm)) = sound {
                while heard < pcm.len() && (heard / FRAME) as i64 * SECOND / RATE as i64 <= time {
                    let part = &pcm[heard..(heard + piece).min(pcm.len())];
                    let at = |b: usize| (b / FRAME) as i64 * SECOND / RATE as i64;
                    w.WriteSample(i, &sample(part, at(heard), at(part.len()))?)?;
                    heard += part.len();
                }
            }
            let s = sample(&p.data, time, next - p.time)?;
            if p.key {
                s.SetUINT32(&MFSampleExtension_CleanPoint, 1)?;
            }
            w.WriteSample(video, &s)?;
        }
        w.Finalize()?;
    }
    Ok(())
}

/// One picture of a finished clip as RGB, about `at` seconds in; also the length in seconds.
pub fn picture(path: &Path, at: f32) -> Result<(image::RgbImage, f32)> {
    unsafe {
        let mut how = None;
        MFCreateAttributes(&mut how, 1)?;
        let how = how.context("MF")?;
        how.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
        let r = MFCreateSourceReaderFromURL(&HSTRING::from(path), &how)?;
        let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        let want = MFCreateMediaType()?;
        want.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        want.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
        r.SetCurrentMediaType(stream, None, &want)?;
        let long = r.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION)?;
        let long = u64::try_from(&long).unwrap_or(0) as f32 / SECOND as f32;
        let goal = (at.clamp(0.0, (long - 0.2).max(0.0)) * SECOND as f32) as i64;
        r.SetCurrentPosition(&windows::core::GUID::zeroed(), &PROPVARIANT::from(goal))?;
        let mut last = None;
        // It starts at the key picture before.
        for _ in 0..200 {
            let (mut flags, mut time, mut s) = (0, 0, None);
            r.ReadSample(stream, 0, None, Some(&mut flags), Some(&mut time), Some(&mut s))?;
            last = s.or(last);
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 || (last.is_some() && time >= goal) {
                break;
            }
        }
        let kind = r.GetCurrentMediaType(stream)?;
        let size = kind.GetUINT64(&MF_MT_FRAME_SIZE)?;
        let (w, h) = ((size >> 32) as usize, (size & 0xffff_ffff) as usize);
        // Coded pictures are padded to blocks of 16; this is the part to show.
        let mut area = [0u8; 16];
        let seen = kind.GetBlob(&MF_MT_MINIMUM_DISPLAY_APERTURE, &mut area, None).is_ok();
        let part = |i: usize| u32::from_le_bytes([area[i], area[i + 1], area[i + 2], area[i + 3]]);
        let b = last.context("resim yok")?.ConvertToContiguousBuffer()?;
        let (mut p, mut len) = (std::ptr::null_mut(), 0);
        b.Lock(&mut p, None, Some(&mut len))?;
        let px = std::slice::from_raw_parts(p, len as usize);
        let rgb: Vec<u8> = px.chunks_exact(4).take(w * h).flat_map(|c| [c[2], c[1], c[0]]).collect();
        b.Unlock()?;
        let img = image::RgbImage::from_raw(w as u32, h as u32, rgb).context("resim eksik")?;
        let (sw, sh) = if seen { (part(8), part(12)) } else { (w as u32, h as u32) };
        Ok((image::imageops::crop_imm(&img, 0, 0, sw.clamp(1, w as u32), sh.clamp(1, h as u32)).to_image(), long))
    }
}
