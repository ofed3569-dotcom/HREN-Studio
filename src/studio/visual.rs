// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Deterministic RGB and DeiT observations for independently trained signal experts.
use super::vision::Encoder;
use crate::network::Sample;
use anyhow::{Context, Result, ensure};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};

const MAX_FILES: usize = 512;
const MAX_FILE_BYTES: usize = 32 * 1024 * 1024;
const MAX_PIXELS: usize = 16 * 1024 * 1024;
const MAX_ROWS: usize = 20_000;
const MAX_DATA: usize = 16 * 1024 * 1024;
const PATCHES: usize = 64;

pub(super) struct VisualDataset {
    pub rows: Vec<Sample>,
    pub groups: Vec<u32>,
    pub files: usize,
}

pub(super) struct Picture {
    pub(super) width: usize,
    pub(super) height: usize,
    pub(super) rgb: Vec<u8>,
}

impl Picture {
    pub(super) fn new(width: usize, height: usize, rgb: Vec<u8>) -> Result<Self> {
        let pixels = width.checked_mul(height).context("image_limit")?;
        ensure!(
            width > 0
                && height > 0
                && width <= 8192
                && height <= 8192
                && pixels <= MAX_PIXELS
                && rgb.len() == pixels * 3,
            "image_limit"
        );
        Ok(Self { width, height, rgb })
    }

    fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        let i = (y * self.width + x) * 3;
        [self.rgb[i], self.rgb[i + 1], self.rgb[i + 2]]
    }

    fn patch_input(&self, x: usize, y: usize, center: bool) -> Result<String> {
        ensure!(
            x > 0 && y > 0 && x + 1 < self.width && y + 1 < self.height,
            "image_limit"
        );
        let mut fields = BTreeMap::new();
        for dy in 0..3 {
            for dx in 0..3 {
                if center || (dx, dy) != (1, 1) {
                    for (channel, value) in ["r", "g", "b"]
                        .into_iter()
                        .zip(self.pixel(x + dx - 1, y + dy - 1))
                    {
                        fields.insert(format!("p{dy}{dx}_{channel}"), normalized(f64::from(value)));
                    }
                }
            }
        }
        Ok(serde_json::to_string(&fields)?)
    }

    fn target(&self, x: usize, y: usize) -> Result<String> {
        let values = self.pixel(x, y).map(|value| normalized(f64::from(value)));
        Ok(serde_json::to_string(&BTreeMap::from([
            ("r", values[0]),
            ("g", values[1]),
            ("b", values[2]),
        ]))?)
    }

    fn descriptor(&self) -> Result<String> {
        let mut fields = BTreeMap::new();
        for row in 0..4 {
            for column in 0..4 {
                let x0 = column * self.width / 4;
                let y0 = row * self.height / 4;
                let x1 = ((column + 1) * self.width / 4).max(x0 + 1);
                let y1 = ((row + 1) * self.height / 4).max(y0 + 1);
                let mut sums = [0u64; 3];
                for y in y0..y1 {
                    for x in x0..x1 {
                        for (sum, value) in sums.iter_mut().zip(self.pixel(x, y)) {
                            *sum += u64::from(value);
                        }
                    }
                }
                let cells = ((x1 - x0) * (y1 - y0)) as f64;
                for (channel, sum) in ["r", "g", "b"].into_iter().zip(sums) {
                    fields.insert(
                        format!("cell{row}{column}_{channel}"),
                        normalized(sum as f64 / cells),
                    );
                }
            }
        }
        Ok(serde_json::to_string(&fields)?)
    }
}

fn normalized(value: f64) -> f32 {
    // Restrict serialized precision to the actual 8-bit RGB resolution.
    ((value / 255.0 * 2.0 - 1.0) * 1_000_000.0).round() as f32 / 1_000_000.0
}

fn mix(mut value: u64) -> u64 {
    value = value.wrapping_add(0x9e3779b97f4a7c15);
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

fn patches(
    picture: &Picture,
    future: Option<&Picture>,
    limit: usize,
    seed: u64,
) -> Result<Vec<Sample>> {
    ensure!(picture.width >= 3 && picture.height >= 3, "image_limit");
    if let Some(next) = future {
        ensure!(next.width >= 3 && next.height >= 3, "image_limit");
    }
    let columns = picture.width - 2;
    let total = columns * (picture.height - 2);
    let count = limit.min(total);
    let mut rows = Vec::with_capacity(count);
    for i in 0..count {
        // Sample a unique interior point within each disjoint interval.
        let first = i * total / count;
        let last = (i + 1) * total / count;
        let index = first + (mix(seed ^ i as u64) % (last - first) as u64) as usize;
        let x = index % columns + 1;
        let y = index / columns + 1;
        let text = picture.patch_input(x, y, future.is_some())?;
        let label = if let Some(next) = future {
            // Same normalized image coordinate, with the target clamped inside.
            let nx = (x * (next.width - 1) / (picture.width - 1)).clamp(1, next.width - 2);
            let ny = (y * (next.height - 1) / (picture.height - 1)).clamp(1, next.height - 2);
            next.target(nx, ny)?
        } else {
            picture.target(x, y)?
        };
        rows.push(Sample { text, label });
    }
    Ok(rows)
}

pub(super) fn check_cancelled(stop: &AtomicBool) -> Result<()> {
    ensure!(!stop.load(Ordering::Relaxed), "cancelled");
    Ok(())
}

fn encode(
    encoder: &Encoder,
    picture: &Picture,
    mask: Option<u64>,
    stop: &AtomicBool,
) -> Result<String> {
    check_cancelled(stop)?;
    let descriptor = encoder.descriptor(picture, mask)?;
    check_cancelled(stop)?;
    Ok(descriptor)
}

fn mask_seed(clean: &str) -> u64 {
    // Keep masks stable across dataset groups and subsequent training sessions.
    let hash = clean.bytes().fold(0xcbf29ce484222325u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x100000001b3)
    });
    mix(hash)
}

fn deit_rows(
    encoder: &Encoder,
    picture: &Picture,
    future: Option<&Picture>,
    stop: &AtomicBool,
) -> Result<Vec<Sample>> {
    let (text, label) = if let Some(next) = future {
        (
            encode(encoder, picture, None, stop)?,
            encode(encoder, next, None, stop)?,
        )
    } else {
        let label = encode(encoder, picture, None, stop)?;
        let text = encode(encoder, picture, Some(mask_seed(&label)), stop)?;
        (text, label)
    };
    Ok(vec![Sample { text, label }])
}

fn is_image(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            matches!(
                ext.to_ascii_lowercase().as_str(),
                "png" | "jpg" | "jpeg" | "bmp"
            )
        })
}

fn image_files(path: &Path, stop: &AtomicBool) -> Result<Vec<PathBuf>> {
    check_cancelled(stop)?;
    let mut files = Vec::new();
    for entry in fs::read_dir(path).context("image_source")? {
        check_cancelled(stop)?;
        let entry = entry.context("image_source")?;
        if entry.file_type().context("image_source")?.is_file() && is_image(&entry.path()) {
            ensure!(files.len() < MAX_FILES, "image_limit");
            files.push(entry.path());
        }
    }
    files.sort();
    check_cancelled(stop)?;
    Ok(files)
}

fn add_rows(
    dataset: &mut VisualDataset,
    rows: Vec<Sample>,
    group: u32,
    bytes: &mut usize,
) -> Result<()> {
    for row in rows {
        *bytes = bytes
            .saturating_add(row.text.len())
            .saturating_add(row.label.len());
        ensure!(
            dataset.rows.len() < MAX_ROWS && *bytes <= MAX_DATA,
            "image_limit"
        );
        dataset.rows.push(row);
        dataset.groups.push(group);
    }
    Ok(())
}

pub(super) fn load_folder(
    path: &Path,
    mode: &str,
    seed: u64,
    encoder: Option<&Encoder>,
    stop: &AtomicBool,
) -> Result<VisualDataset> {
    check_cancelled(stop)?;
    let encoder = match mode {
        "deit-classes" | "deit-images" | "deit-frames" => {
            Some(encoder.context("vision_unavailable")?)
        }
        "image-classes" | "self-images" | "self-frames" => None,
        _ => anyhow::bail!("image_source"),
    };
    let mut dataset = VisualDataset {
        rows: vec![],
        groups: vec![],
        files: 0,
    };
    let mut bytes = 0;
    let mut compressed = 0u64;
    let mut decoded_pixels = 0usize;
    let mut load = |file: &Path| -> Result<Picture> {
        check_cancelled(stop)?;
        compressed = compressed.saturating_add(fs::metadata(file).context("image_source")?.len());
        ensure!(compressed <= 512 * 1024 * 1024, "image_limit");
        let picture = decode(file)?;
        check_cancelled(stop)?;
        decoded_pixels = decoded_pixels.saturating_add(picture.width * picture.height);
        ensure!(decoded_pixels <= 128 * 1024 * 1024, "image_limit");
        Ok(picture)
    };
    if matches!(mode, "image-classes" | "deit-classes") {
        let mut folders = Vec::new();
        for entry in fs::read_dir(path).context("image_source")? {
            check_cancelled(stop)?;
            let entry = entry.context("image_source")?;
            if entry.file_type().context("image_source")?.is_dir() {
                ensure!(folders.len() < 64, "image_class");
                folders.push(entry.path());
            }
        }
        folders.sort();
        for folder in folders {
            check_cancelled(stop)?;
            let label = folder
                .file_name()
                .and_then(|name| name.to_str())
                .context("image_class")?;
            ensure!(
                !label.is_empty()
                    && label.trim() == label
                    && label.len() <= 128
                    && !label.chars().any(char::is_control),
                "image_class"
            );
            let files = image_files(&folder, stop)?;
            for file in files {
                ensure!(dataset.files < MAX_FILES, "image_limit");
                let picture = load(&file)?;
                let group = dataset.files as u32;
                let text = match encoder {
                    Some(encoder) => encode(encoder, &picture, None, stop)?,
                    None => picture.descriptor()?,
                };
                add_rows(
                    &mut dataset,
                    vec![Sample {
                        text,
                        label: label.to_owned(),
                    }],
                    group,
                    &mut bytes,
                )?;
                dataset.files += 1;
            }
        }
        check_cancelled(stop)?;
        ensure!(
            dataset
                .rows
                .iter()
                .map(|sample| &sample.label)
                .collect::<std::collections::BTreeSet<_>>()
                .len()
                >= 2,
            "image_class"
        );
    } else {
        let files = image_files(path, stop)?;
        let frames = matches!(mode, "self-frames" | "deit-frames");
        ensure!(files.len() >= if frames { 2 } else { 1 }, "image_source");
        // Non-overlapping adjacent pairs keep a physical frame in a single group.
        let group_size = if frames { 2 } else { 1 };
        let groups = files.len() / group_size;
        let limit = PATCHES.min(MAX_ROWS / groups).max(1);
        for (i, pair) in files.chunks_exact(group_size).enumerate() {
            let first = load(&pair[0])?;
            let second = if frames { Some(load(&pair[1])?) } else { None };
            let rows = match encoder {
                Some(encoder) => deit_rows(encoder, &first, second.as_ref(), stop)?,
                None => patches(&first, second.as_ref(), limit, mix(seed ^ i as u64))?,
            };
            add_rows(&mut dataset, rows, i as u32, &mut bytes)?;
            dataset.files += group_size;
        }
    }
    check_cancelled(stop)?;
    ensure!(!dataset.rows.is_empty(), "image_source");
    Ok(dataset)
}

/// Prepare the same numerical input schema from a single local image.
pub(super) fn image_input(path: &Path, mode: &str, encoder: Option<&Encoder>) -> Result<String> {
    match mode {
        "deit-classes" | "deit-images" | "deit-frames" | "deit-video" => encoder
            .context("vision_unavailable")?
            .descriptor(&decode(path)?, None),
        "image-classes" => decode(path)?.descriptor(),
        "self-images" | "self-frames" | "self-video" => {
            let picture = decode(path)?;
            picture.patch_input(picture.width / 2, picture.height / 2, mode != "self-images")
        }
        _ => anyhow::bail!("image_source"),
    }
}

/// Stream non-overlapping sampled frame pairs using the same visual features
/// and group semantics as the image-folder training source.
pub(super) struct FramePairs<'a> {
    dataset: VisualDataset,
    pending: Option<Picture>,
    bytes: usize,
    seed: u64,
    encoder: Option<&'a Encoder>,
    stop: &'a AtomicBool,
}

impl<'a> FramePairs<'a> {
    pub(super) fn new(seed: u64, encoder: Option<&'a Encoder>, stop: &'a AtomicBool) -> Self {
        Self {
            dataset: VisualDataset {
                rows: vec![],
                groups: vec![],
                files: 0,
            },
            pending: None,
            bytes: 0,
            seed,
            encoder,
            stop,
        }
    }

    pub(super) fn push(&mut self, picture: Picture) -> Result<()> {
        check_cancelled(self.stop)?;
        if let Some(previous) = self.pending.take() {
            let group = (self.dataset.files / 2) as u32;
            let rows = match self.encoder {
                Some(encoder) => deit_rows(encoder, &previous, Some(&picture), self.stop)?,
                None => patches(
                    &previous,
                    Some(&picture),
                    PATCHES,
                    mix(self.seed ^ u64::from(group)),
                )?,
            };
            add_rows(&mut self.dataset, rows, group, &mut self.bytes)?;
            self.dataset.files += 2;
        } else {
            self.pending = Some(picture);
        }
        Ok(())
    }

    pub(super) fn finish(self) -> Result<VisualDataset> {
        check_cancelled(self.stop)?;
        ensure!(!self.dataset.rows.is_empty(), "video_source");
        Ok(self.dataset)
    }
}

#[cfg(windows)]
pub(super) fn decode(path: &Path) -> Result<Picture> {
    use std::io::Read;
    use windows::Win32::{
        Foundation::RPC_E_CHANGED_MODE,
        Graphics::Imaging::*,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
    };
    struct Apartment(bool);
    impl Drop for Apartment {
        fn drop(&mut self) {
            if self.0 {
                // Balanced with the successful CoInitializeEx on this thread.
                unsafe { CoUninitialize() };
            }
        }
    }
    ensure!(is_image(path), "image_source");
    let mut file = fs::File::open(path).context("image_source")?;
    let length = file.metadata().context("image_source")?.len();
    ensure!(length > 0 && length <= MAX_FILE_BYTES as u64, "image_limit");
    let mut bytes = Vec::new();
    file.by_ref()
        .take(MAX_FILE_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .context("image_source")?;
    ensure!(bytes.len() <= MAX_FILE_BYTES, "image_limit");
    // All WIC interfaces and the borrowed memory stream stay in this apartment.
    unsafe {
        let status = CoInitializeEx(None, COINIT_MULTITHREADED);
        ensure!(
            status.is_ok() || status == RPC_E_CHANGED_MODE,
            "image_decode"
        );
        let _apartment = Apartment(status.is_ok());
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
                .context("image_decode")?;
        let stream = factory.CreateStream().context("image_decode")?;
        stream
            .InitializeFromMemory(&bytes)
            .context("image_decode")?;
        let decoder = factory
            .CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)
            .context("image_decode")?;
        let format = decoder.GetContainerFormat().context("image_decode")?;
        ensure!(
            [
                GUID_ContainerFormatBmp,
                GUID_ContainerFormatPng,
                GUID_ContainerFormatJpeg
            ]
            .contains(&format),
            "image_decode"
        );
        let frame = decoder.GetFrame(0).context("image_decode")?;
        let (mut width, mut height) = (0u32, 0u32);
        frame
            .GetSize(&mut width, &mut height)
            .context("image_decode")?;
        let pixels = (width as usize)
            .checked_mul(height as usize)
            .context("image_limit")?;
        ensure!(
            width > 0 && height > 0 && width <= 8192 && height <= 8192 && pixels <= MAX_PIXELS,
            "image_limit"
        );
        let converter = factory.CreateFormatConverter().context("image_decode")?;
        converter
            .Initialize(
                &frame,
                &GUID_WICPixelFormat24bppRGB,
                WICBitmapDitherTypeNone,
                None::<&IWICPalette>,
                0.0,
                WICBitmapPaletteTypeCustom,
            )
            .context("image_decode")?;
        let mut rgb = Vec::new();
        rgb.try_reserve_exact(pixels * 3).context("image_limit")?;
        rgb.resize(pixels * 3, 0);
        converter
            .CopyPixels(std::ptr::null(), width * 3, &mut rgb)
            .context("image_decode")?;
        Picture::new(width as usize, height as usize, rgb)
    }
}

#[cfg(not(windows))]
pub(super) fn decode(_path: &Path) -> Result<Picture> {
    anyhow::bail!("image_decode")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(width: usize, height: usize, rgb: [u8; 3]) -> Picture {
        Picture::new(width, height, rgb.repeat(width * height)).unwrap()
    }

    #[test]
    fn cancelled_folder_loading_fails_before_reading_sources() {
        let stop = AtomicBool::new(true);
        let result = load_folder(Path::new(""), "self-images", 42, None, &stop);
        assert!(matches!(result, Err(error) if error.to_string() == "cancelled"));
    }

    #[test]
    fn deit_folder_loading_requires_encoder() {
        let stop = AtomicBool::new(false);
        for mode in ["deit-classes", "deit-images", "deit-frames"] {
            let result = load_folder(Path::new(""), mode, 42, None, &stop);
            assert!(matches!(result, Err(error) if error.to_string() == "vision_unavailable"));
        }
        for mode in ["deit-classes", "deit-images", "deit-frames", "deit-video"] {
            let result = image_input(Path::new(""), mode, None);
            assert!(matches!(result, Err(error) if error.to_string() == "vision_unavailable"));
        }
    }

    #[cfg(windows)]
    #[test]
    fn wic_decodes_real_bmp_pixels() -> Result<()> {
        use std::{
            io::Write,
            time::{SystemTime, UNIX_EPOCH},
        };
        struct Temp(PathBuf);
        impl Drop for Temp {
            fn drop(&mut self) {
                let _ = fs::remove_file(&self.0);
            }
        }
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let path =
            std::env::temp_dir().join(format!("hren-visual-{}-{stamp}.bmp", std::process::id()));
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        let _cleanup = Temp(path.clone());
        // A 3 × 3, 24-bit bottom-up BMP with red, green, blue rows.
        let mut bmp = vec![0u8; 54 + 36];
        bmp[..2].copy_from_slice(b"BM");
        bmp[2..6].copy_from_slice(&90u32.to_le_bytes());
        bmp[10..14].copy_from_slice(&54u32.to_le_bytes());
        bmp[14..18].copy_from_slice(&40u32.to_le_bytes());
        bmp[18..22].copy_from_slice(&3i32.to_le_bytes());
        bmp[22..26].copy_from_slice(&3i32.to_le_bytes());
        bmp[26..28].copy_from_slice(&1u16.to_le_bytes());
        bmp[28..30].copy_from_slice(&24u16.to_le_bytes());
        bmp[34..38].copy_from_slice(&36u32.to_le_bytes());
        for (row, bgr) in [[255, 0, 0], [0, 255, 0], [0, 0, 255]]
            .into_iter()
            .enumerate()
        {
            for x in 0..3 {
                let offset = 54 + row * 12 + x * 3;
                bmp[offset..offset + 3].copy_from_slice(&bgr);
            }
        }
        file.write_all(&bmp)?;
        drop(file);
        let image = decode(&path)?;
        assert_eq!(image.pixel(0, 0), [255, 0, 0]);
        assert_eq!(image.pixel(1, 1), [0, 255, 0]);
        assert_eq!(image.pixel(2, 2), [0, 0, 255]);
        let input: BTreeMap<String, f32> =
            serde_json::from_str(&image_input(&path, "self-images", None)?)?;
        assert_eq!(input.len(), 24);
        Ok(())
    }

    #[test]
    fn masks_center_and_uses_actual_rgb() {
        let mut picture = solid(3, 3, [0, 0, 255]);
        picture.rgb[12..15].copy_from_slice(&[255, 0, 0]);
        let rows = patches(&picture, None, 64, 42).unwrap();
        assert_eq!(rows.len(), 1);
        let input: BTreeMap<String, f32> = serde_json::from_str(&rows[0].text).unwrap();
        assert_eq!(input.len(), 24);
        assert!(!input.contains_key("p11_r"));
        assert_eq!(input["p00_b"], 1.0);
        let target: BTreeMap<String, f32> = serde_json::from_str(&rows[0].label).unwrap();
        assert_eq!(target["r"], 1.0);
        assert_eq!(target["b"], -1.0);
    }

    #[test]
    fn next_frame_uses_previous_neighborhood_and_later_pixels() {
        let previous = solid(5, 6, [0, 255, 0]);
        let next = solid(3, 8, [255, 0, 255]);
        let rows = patches(&previous, Some(&next), 64, 5).unwrap();
        assert_eq!(rows.len(), 12);
        let input: BTreeMap<String, f32> = serde_json::from_str(&rows[0].text).unwrap();
        assert_eq!(input.len(), 27);
        assert_eq!(input["p11_g"], 1.0);
        let target: BTreeMap<String, f32> = serde_json::from_str(&rows[0].label).unwrap();
        assert_eq!(target["g"], -1.0);
        assert_eq!(target["r"], 1.0);
        assert_eq!(
            rows.iter().map(|row| &row.text).collect::<Vec<_>>(),
            patches(&previous, Some(&next), 64, 5)
                .unwrap()
                .iter()
                .map(|row| &row.text)
                .collect::<Vec<_>>()
        );
    }

    #[test]
    fn spatial_descriptor_is_normalized_and_works_for_tiny_images() {
        let picture = solid(1, 1, [255, 0, 128]);
        let descriptor: BTreeMap<String, f32> =
            serde_json::from_str(&picture.descriptor().unwrap()).unwrap();
        assert_eq!(descriptor.len(), 48);
        assert_eq!(descriptor["cell00_r"], 1.0);
        assert_eq!(descriptor["cell33_g"], -1.0);
        assert!((descriptor["cell12_b"] - (1.0 / 255.0)).abs() < 0.000001);
        assert!(patches(&picture, None, 64, 42).is_err());
    }
}
