// Copyright (c) 2027 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Optional local visual tokenizer. No model or original media is stored in projects.
mod pixels;
mod transformer;

use super::{visual::Picture, web};
use crate::{
    project::{atomic_write, check_memory, read_limited, write_json_limited},
    system,
};
use anyhow::{Context, Result, ensure};
use serde::Serialize;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::path::Path;
pub(super) use transformer::Encoder;

const GRID: usize = 14;
const PATCHES: usize = GRID * GRID;
const DIM: usize = 192;
const NAME: &str = "deit-tiny-21d4764d.safetensors";
pub(super) const SIZE: usize = 22_883_348;
const SHA256: &str = "21d4764d94f6c3ffdb6da3581115a0a1ee2d505537d96883b540e54766407c9e";
#[cfg(windows)]
pub(super) const URL: &str = "https://huggingface.co/timm/deit_tiny_patch16_224.fb_in1k/resolve/80e968688553f219e4a86f940ed945a23709c16f/model.safetensors";

fn verify(bytes: &[u8]) -> Result<()> {
    ensure!(
        bytes.len() == SIZE
            && Sha256::digest(bytes).iter().enumerate().all(|(i, &byte)| {
                u8::from_str_radix(&SHA256[i * 2..i * 2 + 2], 16) == Ok(byte)
            }),
        "vision_weights"
    );
    Ok(())
}

pub(super) fn ready(home: &Path) -> bool {
    std::fs::metadata(home.join(NAME)).is_ok_and(|f| f.is_file() && f.len() == SIZE as u64)
}

fn read(path: &Path) -> Result<Vec<u8>> {
    ensure!(
        std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() == SIZE as u64),
        "vision_weights"
    );
    let bytes = read_limited(path, SIZE).context("vision_weights")?;
    verify(&bytes)?;
    Ok(bytes)
}

pub(super) fn install(home: &Path, file: Option<&Path>) -> Result<()> {
    check_memory(system::available(), SIZE * 6)?;
    let bytes = if let Some(path) = file {
        read(path)?
    } else {
        let bytes = web::vision_weights().context("vision_download")?;
        verify(&bytes)?;
        bytes
    };
    // Finish validating the entire model before replacing any installed copy.
    Encoder::load(&bytes).context("vision_weights")?;
    atomic_write(&home.join(NAME), &bytes).context("vision_install")
}

pub(super) fn matches_input(names: &[String]) -> bool {
    names.len() == DIM && (0..DIM).all(|i| names.contains(&format!("deit_{i:03}")))
}

pub(super) fn describe(meta: &mut Value) {
    meta["tokensPerImage"] = json!(PATCHES);
    meta["dimensions"] = json!(DIM);
}

fn signal(cls: &[f32]) -> Result<Value> {
    let length = cls.iter().map(|x| x * x).sum::<f32>().sqrt();
    ensure!(
        cls.len() == DIM && length.is_finite() && length > 0.0,
        "vision_compute"
    );
    let mut fields = serde_json::Map::new();
    for (i, &v) in cls.iter().enumerate() {
        let x = (f64::from(v / length) * 1e6).round() / 1e6;
        fields.insert(format!("deit_{i:03}"), json!(x));
    }
    Ok(Value::Object(fields))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct TokenFile<'a> {
    format: &'static str,
    model: &'static str,
    sha256: &'static str,
    grid: [usize; 2],
    patch_size: usize,
    dimensions: usize,
    cls: &'a [f32],
    patches: Vec<&'a [f32]>,
    signal: Value,
}

impl Encoder {
    pub(super) fn open(home: &Path) -> Result<Self> {
        check_memory(system::available(), SIZE * 6)?;
        let path = home.join(NAME);
        ensure!(path.is_file(), "vision_unavailable");
        Self::load(&read(&path)?).context("vision_weights")
    }

    pub(super) fn for_source(home: &Path, mode: &str) -> Result<Option<Self>> {
        mode.starts_with("deit-")
            .then(|| Self::open(home))
            .transpose()
    }

    pub(super) fn descriptor(&self, picture: &Picture, mask: Option<u64>) -> Result<String> {
        let output = self.forward(picture, mask)?;
        Ok(signal(&output[..DIM])?.to_string())
    }

    pub(super) fn export(&self, picture: &Picture, path: &Path) -> Result<()> {
        let output = self.forward(picture, None)?;
        let (cls, patches) = output.split_at(DIM);
        let tokens = TokenFile {
            format: "hren-vision-v1",
            model: "timm/deit_tiny_patch16_224.fb_in1k",
            sha256: SHA256,
            grid: [GRID, GRID],
            patch_size: 16,
            dimensions: DIM,
            cls,
            patches: patches
                .as_chunks::<DIM>()
                .0
                .iter()
                .map(|p| p.as_slice())
                .collect(),
            signal: signal(cls)?,
        };
        write_json_limited(path, &tokens, 2 * 1024 * 1024).context("vision_export")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signal_is_normalized_and_fields_are_exact() -> Result<()> {
        let mut x = [0.0; DIM];
        x[0] = 3.0;
        x[191] = -4.0;
        let s = signal(&x)?;
        assert_eq!(s["deit_000"], 0.6);
        assert_eq!(s["deit_191"], -0.8);
        let mut names: Vec<_> = s.as_object().unwrap().keys().cloned().rev().collect();
        assert!(matches_input(&names));
        names[1] = names[0].clone();
        assert!(!matches_input(&names));
        assert!(signal(&[0.0; DIM]).is_err());
        assert!(verify(b"corrupt").is_err());
        Ok(())
    }

    #[cfg(windows)]
    #[test]
    #[ignore = "explicit network check against the pinned public checkpoint"]
    fn pinned_download() -> Result<()> {
        verify(&web::vision_weights()?)
    }

    #[test]
    #[ignore = "set HREN_DEIT_MODEL to the pinned safetensors file"]
    fn real_checkpoint_reference() -> Result<()> {
        let path = std::env::var_os("HREN_DEIT_MODEL").context("HREN_DEIT_MODEL")?;
        let encoder = Encoder::load(&read(Path::new(&path))?)?;
        let pixels = (0..248 * 248 * 3)
            .map(|p| {
                let (x, y, c) = (p / 3 % 248, p / (248 * 3), p % 3);
                ((x * 13 + y * 7 + c * 37 + x * y % 53) % 256) as u8
            })
            .collect();
        let image = Picture::new(248, 248, pixels)?;
        let start = std::time::Instant::now();
        let clean = encoder.forward(&image, None)?;
        eprintln!(
            "CPU encoder {:.2} ms",
            start.elapsed().as_secs_f64() * 1000.
        );
        assert_eq!(clean.len(), 197 * 192);
        // Independent double-precision reference, including spatial positions
        // at the beginning, middle and end of the sequence.
        for (index, expected) in [
            (0, -0.5358469),
            (1, 0.9667745),
            (87, -1.9152675),
            (191, -1.1815819),
            (192, 0.7654059),
            (10921, 4.470894),
            (22500, 1.1522647),
            (37823, -1.4616205),
        ] {
            assert!((clean[index] - expected).abs() < 0.001);
        }
        let masked = encoder.forward(&image, Some(7))?;
        assert_ne!(signal(&clean[..DIM])?, signal(&masked[..DIM])?);
        if let Some(path) = std::env::var_os("HREN_DEIT_REFERENCE") {
            let reference: Vec<f32> = serde_json::from_slice(&std::fs::read(path)?)?;
            assert_eq!(clean.len(), reference.len());
            let errors: Vec<_> = clean
                .iter()
                .zip(reference)
                .map(|(x, y)| (x - y).abs())
                .collect();
            let max = errors.iter().copied().fold(0.0, f32::max);
            let mean = errors.iter().sum::<f32>() / errors.len() as f32;
            eprintln!(
                "{} values, reference MAE {mean:.8}, max {max:.8}",
                errors.len()
            );
            assert!(max < 0.001 && mean < 0.00005);
        }
        Ok(())
    }
}
