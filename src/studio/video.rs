// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Local Media Foundation decoding for bounded, sampled visual frame pairs.
use super::{
    vision::Encoder,
    visual::{FramePairs, Picture, VisualDataset, check_cancelled},
};
use anyhow::{Context, Result, ensure};
use std::{path::Path, sync::atomic::AtomicBool};

const TICKS_PER_SECOND: i64 = 10_000_000;
const MAX_SECONDS: i64 = 120;
const MAX_FRAMES: usize = 128;
const MAX_READS: usize = 8192;
const MAX_FILE_BYTES: u64 = 512 * 1024 * 1024;
const MAX_FRAME_PIXELS: usize = 8 * 1024 * 1024;
const MAX_BUFFER_BYTES: usize = 64 * 1024 * 1024;
const MAX_DECODE_PIXELS: u64 = 4_000_000_000;

#[derive(Default)]
struct Sampling {
    first: Option<i64>,
    last: Option<i64>,
    count: usize,
}

impl Sampling {
    fn finished(&self, timestamp: i64) -> bool {
        self.count >= MAX_FRAMES
            || self.first.is_some_and(|first| {
                timestamp.saturating_sub(first) > MAX_SECONDS * TICKS_PER_SECOND
            })
    }

    fn accept(&mut self, timestamp: i64) -> bool {
        if self.finished(timestamp)
            || self
                .last
                .is_some_and(|last| timestamp.saturating_sub(last) < TICKS_PER_SECOND)
        {
            return false;
        }
        self.first.get_or_insert(timestamp);
        self.last = Some(timestamp);
        self.count += 1;
        true
    }
}

fn dimensions(width: usize, height: usize) -> Result<usize> {
    let pixels = width.checked_mul(height).context("video_limit")?;
    ensure!(
        width >= 3 && height >= 3 && width <= 4096 && height <= 4096 && pixels <= MAX_FRAME_PIXELS,
        "video_limit"
    );
    Ok(pixels)
}

// RGB32 is little-endian B,G,R,X. Scanline zero may be at either end of
// the locked buffer; pitch includes any per-row padding.
fn convert_rgb32(
    bytes: &[u8],
    width: usize,
    height: usize,
    pitch: i32,
    scanline: usize,
) -> Result<Vec<u8>> {
    let pixels = dimensions(width, height)?;
    let row_bytes = width * 4;
    ensure!(
        pitch.unsigned_abs() as usize >= row_bytes && bytes.len() <= MAX_BUFFER_BYTES,
        "video_decode"
    );
    let mut rgb = Vec::new();
    rgb.try_reserve_exact(pixels * 3).context("video_limit")?;
    for row in 0..height {
        let offset = scanline as i64 + row as i64 * i64::from(pitch);
        let offset = usize::try_from(offset).context("video_decode")?;
        let end = offset.checked_add(row_bytes).context("video_decode")?;
        let row = bytes.get(offset..end).context("video_decode")?;
        for pixel in row.as_chunks::<4>().0 {
            rgb.extend_from_slice(&[pixel[2], pixel[1], pixel[0]]);
        }
    }
    Ok(rgb)
}

#[cfg(windows)]
mod windows_decode {
    use super::*;
    use std::{
        fs,
        os::windows::ffi::OsStrExt,
        path::{Component, Prefix},
        ptr, slice,
        time::{Duration, Instant},
    };
    use windows::{
        Win32::{
            Foundation::RPC_E_CHANGED_MODE,
            Media::MediaFoundation::*,
            System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
        },
        core::{Interface, PCWSTR},
    };

    struct Apartment(bool);
    impl Drop for Apartment {
        fn drop(&mut self) {
            if self.0 {
                unsafe { CoUninitialize() };
            }
        }
    }

    struct Foundation;
    impl Drop for Foundation {
        fn drop(&mut self) {
            let _ = unsafe { MFShutdown() };
        }
    }

    struct Format {
        width: usize,
        height: usize,
        pitch: i32,
    }

    fn media_dimensions(media: &IMFMediaType) -> Result<(usize, usize)> {
        let size = unsafe { media.GetUINT64(&MF_MT_FRAME_SIZE) }.context("video_decode")?;
        let width = (size >> 32) as usize;
        let height = (size & 0xffff_ffff) as usize;
        dimensions(width, height)?;
        Ok((width, height))
    }

    fn format(reader: &IMFSourceReader, stream: u32) -> Result<Format> {
        let media = unsafe { reader.GetCurrentMediaType(stream) }.context("video_decode")?;
        ensure!(
            unsafe { media.GetGUID(&MF_MT_SUBTYPE) }.context("video_decode")?
                == MFVideoFormat_RGB32,
            "video_decode"
        );
        let (width, height) = media_dimensions(&media)?;
        let pitch = match unsafe { media.GetUINT32(&MF_MT_DEFAULT_STRIDE) } {
            Ok(value) => value as i32,
            Err(_) => {
                unsafe { MFGetStrideForBitmapInfoHeader(MFVideoFormat_RGB32.data1, width as u32) }
                    .context("video_decode")?
            }
        };
        ensure!(pitch.unsigned_abs() as usize >= width * 4, "video_decode");
        Ok(Format {
            width,
            height,
            pitch,
        })
    }

    fn picture(sample: &IMFSample, format: &Format) -> Result<Picture> {
        let buffer = unsafe { sample.ConvertToContiguousBuffer() }.context("video_decode")?;
        let width = format.width;
        let height = format.height;
        let rgb = if let Ok(two_d) = buffer.cast::<IMF2DBuffer2>() {
            let mut first = ptr::null_mut();
            let mut base = ptr::null_mut();
            let mut length = 0u32;
            let mut pitch = 0i32;
            // Lock2DSize supplies the actual stride, scanline-zero pointer and
            // complete allocation extent, including bottom-up buffers.
            unsafe {
                two_d.Lock2DSize(
                    MF2DBuffer_LockFlags_Read,
                    &mut first,
                    &mut pitch,
                    &mut base,
                    &mut length,
                )
            }
            .context("video_decode")?;
            let converted = (|| {
                ensure!(
                    !first.is_null() && !base.is_null() && length as usize <= MAX_BUFFER_BYTES,
                    "video_decode"
                );
                let offset = (first as usize)
                    .checked_sub(base as usize)
                    .context("video_decode")?;
                let bytes = unsafe { slice::from_raw_parts(base, length as usize) };
                convert_rgb32(bytes, width, height, pitch, offset)
            })();
            let unlocked = unsafe { two_d.Unlock2D() }.context("video_decode");
            let rgb = converted?;
            unlocked?;
            rgb
        } else {
            let mut base = ptr::null_mut();
            let mut length = 0u32;
            let mut capacity = 0u32;
            unsafe { buffer.Lock(&mut base, Some(&mut capacity), Some(&mut length)) }
                .context("video_decode")?;
            let converted = (|| {
                ensure!(
                    !base.is_null() && length <= capacity && length as usize <= MAX_BUFFER_BYTES,
                    "video_decode"
                );
                let pitch = format.pitch;
                let offset = if pitch < 0 {
                    (pitch.unsigned_abs() as usize)
                        .checked_mul(height - 1)
                        .context("video_decode")?
                } else {
                    0
                };
                let bytes = unsafe { slice::from_raw_parts(base, length as usize) };
                convert_rgb32(bytes, width, height, pitch, offset)
            })();
            let unlocked = unsafe { buffer.Unlock() }.context("video_decode");
            let rgb = converted?;
            unlocked?;
            rgb
        };
        Picture::new(width, height, rgb).context("video_decode")
    }

    pub(super) fn load(
        path: &Path,
        seed: u64,
        encoder: Option<&Encoder>,
        stop: &AtomicBool,
    ) -> Result<VisualDataset> {
        ensure!(
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| matches!(
                    ext.to_ascii_lowercase().as_str(),
                    "mp4" | "mov" | "avi"
                )),
            "video_source"
        );
        let path = fs::canonicalize(path).context("video_source")?;
        ensure!(
            matches!(path.components().next(), Some(Component::Prefix(prefix))
            if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_))),
            "video_source"
        );
        let metadata = fs::metadata(&path).context("video_source")?;
        ensure!(
            metadata.is_file() && metadata.len() > 0 && metadata.len() <= MAX_FILE_BYTES,
            "video_limit"
        );
        let wide: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
        let status = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        ensure!(
            status.is_ok() || status == RPC_E_CHANGED_MODE,
            "video_decode"
        );
        let _apartment = Apartment(status.is_ok());
        unsafe { MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) }.context("video_decode")?;
        let _foundation = Foundation;
        // Use a file byte stream rather than a URL-enabled source resolver.
        let file = unsafe {
            MFCreateFile(
                MF_ACCESSMODE_READ,
                MF_OPENMODE_FAIL_IF_NOT_EXIST,
                MF_FILEFLAGS_NONE,
                PCWSTR(wide.as_ptr()),
            )
        }
        .context("video_source")?;
        let mut attributes = None;
        unsafe { MFCreateAttributes(&mut attributes, 2) }.context("video_decode")?;
        let attributes = attributes.context("video_decode")?;
        unsafe {
            attributes.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1)?;
            attributes.SetUINT32(&MF_SOURCE_READER_DISABLE_DXVA, 1)?;
        }
        let reader = unsafe { MFCreateSourceReaderFromByteStream(&file, &attributes) }
            .context("video_decode")?;
        let stream = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
        unsafe {
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false)?;
            reader.SetStreamSelection(stream, true)?;
        }
        let native = unsafe { reader.GetNativeMediaType(stream, 0) }.context("video_decode")?;
        media_dimensions(&native)?;
        let output = unsafe { MFCreateMediaType() }.context("video_decode")?;
        unsafe {
            output.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
            output.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)?;
            reader.SetCurrentMediaType(stream, None, &output)?;
        }
        let mut current = format(&reader, stream)?;
        let mut sampling = Sampling::default();
        let mut pairs = FramePairs::new(seed, encoder, stop);
        let mut decoded_pixels = 0u64;
        let start = Instant::now();
        for _ in 0..MAX_READS {
            check_cancelled(stop)?;
            if start.elapsed() >= Duration::from_secs(90) || decoded_pixels >= MAX_DECODE_PIXELS {
                break;
            }
            let mut flags = 0u32;
            let mut timestamp = 0i64;
            let mut sample = None;
            unsafe {
                reader.ReadSample(
                    stream,
                    0,
                    None,
                    Some(&mut flags),
                    Some(&mut timestamp),
                    Some(&mut sample),
                )
            }
            .context("video_decode")?;
            check_cancelled(stop)?;
            ensure!(
                flags & MF_SOURCE_READERF_ERROR.0 as u32 == 0,
                "video_decode"
            );
            if flags
                & (MF_SOURCE_READERF_CURRENTMEDIATYPECHANGED.0
                    | MF_SOURCE_READERF_NATIVEMEDIATYPECHANGED.0) as u32
                != 0
            {
                current = format(&reader, stream)?;
            }
            if let Some(sample) = sample {
                decoded_pixels =
                    decoded_pixels.saturating_add((current.width * current.height) as u64);
                if sampling.finished(timestamp) {
                    break;
                }
                if sampling.accept(timestamp) {
                    pairs.push(picture(&sample, &current)?)?;
                }
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 || sampling.count >= MAX_FRAMES {
                break;
            }
        }
        pairs.finish()
    }
}

pub(super) fn load_video(
    path: &Path,
    seed: u64,
    encoder: Option<&Encoder>,
    stop: &AtomicBool,
) -> Result<VisualDataset> {
    check_cancelled(stop)?;
    #[cfg(windows)]
    {
        windows_decode::load(path, seed, encoder, stop)
    }
    #[cfg(not(windows))]
    {
        let _ = (path, seed, encoder);
        anyhow::bail!("video_decode")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampling_is_deterministic_and_bounded() {
        let mut sampling = Sampling::default();
        assert!(sampling.accept(15));
        assert!(!sampling.accept(14));
        assert!(!sampling.accept(15 + TICKS_PER_SECOND / 2));
        assert!(sampling.accept(15 + TICKS_PER_SECOND));
        assert!(sampling.accept(15 + MAX_SECONDS * TICKS_PER_SECOND));
        assert!(sampling.finished(16 + MAX_SECONDS * TICKS_PER_SECOND));
    }

    #[test]
    fn rgb32_corrects_bottom_up_stride_and_ignores_padding() -> Result<()> {
        let mut source = vec![0u8; 3 * 16]; // 3 pixels + four padding bytes
        for (row, bgr) in [[255, 0, 0, 0], [0, 255, 0, 0], [0, 0, 255, 0]]
            .into_iter()
            .enumerate()
        {
            for x in 0..3 {
                let offset = row * 16 + x * 4;
                source[offset..offset + 4].copy_from_slice(&bgr);
            }
        }
        let rgb = convert_rgb32(&source, 3, 3, -16, 32)?;
        assert_eq!(&rgb[..9], [255, 0, 0].repeat(3));
        assert_eq!(&rgb[9..18], [0, 255, 0].repeat(3));
        assert_eq!(&rgb[18..], [0, 0, 255].repeat(3));
        assert!(convert_rgb32(&source, 3, 3, -16, 16).is_err());
        assert!(convert_rgb32(&source[..20], 3, 3, 16, 0).is_err());
        Ok(())
    }

    #[test]
    fn video_pairs_share_the_visual_signal_schema() -> Result<()> {
        let stop = AtomicBool::new(false);
        let mut pairs = FramePairs::new(42, None, &stop);
        pairs.push(Picture::new(3, 3, [0, 255, 0].repeat(9))?)?;
        pairs.push(Picture::new(3, 3, [255, 0, 255].repeat(9))?)?;
        pairs.push(Picture::new(3, 3, [0, 0, 0].repeat(9))?)?;
        let dataset = pairs.finish()?;
        assert_eq!(dataset.files, 2);
        assert_eq!(dataset.groups, [0]);
        let input: std::collections::BTreeMap<String, f32> =
            serde_json::from_str(&dataset.rows[0].text)?;
        let label: std::collections::BTreeMap<String, f32> =
            serde_json::from_str(&dataset.rows[0].label)?;
        assert_eq!(input.len(), 27);
        assert_eq!(input["p11_g"], 1.0);
        assert_eq!(label["r"], 1.0);
        Ok(())
    }

    #[test]
    fn cancelled_frame_pairs_do_not_return_partial_dataset() -> Result<()> {
        let stop = AtomicBool::new(false);
        let mut pairs = FramePairs::new(42, None, &stop);
        pairs.push(Picture::new(3, 3, [0, 255, 0].repeat(9))?)?;
        pairs.push(Picture::new(3, 3, [255, 0, 255].repeat(9))?)?;
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(matches!(pairs.finish(), Err(error) if error.to_string() == "cancelled"));
        Ok(())
    }
}
