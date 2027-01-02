// Copyright (c) 2027 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! RGB to row-major 16×16 patches, CHW inside each patch.
use super::{GRID, PATCHES, Picture};
const SIDE: usize = 224;
const PATCH: usize = SIDE / GRID;
pub(super) const FEATURES: usize = 3 * PATCH * PATCH;
const SHORT: usize = 248;
const MEAN: [f32; 3] = [0.485, 0.456, 0.406];
const STD: [f32; 3] = [0.229, 0.224, 0.225];

fn cubic(x: f64) -> f64 {
    let x = x.abs();
    if x < 1.0 {
        ((1.5 * x - 2.5) * x) * x + 1.0
    } else if x < 2.0 {
        ((-0.5 * x + 2.5) * x - 4.0) * x + 2.0
    } else {
        0.0
    }
}

// Compute only the center crop. Even a very wide panorama never needs a
// full-width resized image. Widen the filter for anti-aliasing on reduction.
fn axis(input: usize, short: usize) -> Vec<Vec<(usize, f64)>> {
    let resized = input * SHORT / short;
    let offset = ((resized - SIDE) as f64 / 2.0).round_ties_even() as usize;
    let scale = input as f64 / resized as f64;
    let width = scale.max(1.0);
    (0..SIDE)
        .map(|p| {
            let center = (p + offset) as f64 * scale + (scale - 1.0) / 2.0;
            let lo = (center - 2.0 * width).ceil().max(0.0) as usize;
            let hi = ((center + 2.0 * width).floor() as usize).min(input - 1);
            let mut taps: Vec<_> = (lo..=hi)
                .map(|i| (i, cubic((i as f64 - center) / width)))
                .collect();
            let sum: f64 = taps.iter().map(|(_, w)| w).sum();
            for (_, weight) in &mut taps {
                *weight /= sum;
            }
            taps
        })
        .collect()
}

fn resample(taps: &[(usize, f64)], values: &[u8], stride: usize) -> u8 {
    taps.iter()
        .map(|&(i, w)| f64::from(values[i * stride]) * w)
        .sum::<f64>()
        .round()
        .clamp(0.0, 255.0) as u8
}

fn hidden(seed: Option<u64>) -> [bool; PATCHES] {
    let mut masked = [false; PATCHES];
    if let Some(mut state) = seed {
        let mut order: [usize; PATCHES] = std::array::from_fn(|i| i);
        for i in 0..PATCHES / 4 {
            let at = i + (crate::network::random(&mut state) % (PATCHES - i) as u64) as usize;
            order.swap(i, at);
            masked[order[i]] = true;
        }
    }
    masked
}

pub(super) fn patches(picture: &Picture, mask: Option<u64>) -> Vec<f32> {
    let short = picture.width.min(picture.height);
    let xs = axis(picture.width, short);
    let ys = axis(picture.height, short);
    let mut rows = vec![0u8; picture.height * SIDE * 3];
    for (row, pixels) in rows
        .as_chunks_mut::<{ SIDE * 3 }>()
        .0
        .iter_mut()
        .zip(picture.rgb.chunks_exact(picture.width * 3))
    {
        for (tap, out) in xs.iter().zip(row.as_chunks_mut::<3>().0) {
            for c in 0..3 {
                out[c] = resample(tap, &pixels[c..], 3);
            }
        }
    }
    let masked = hidden(mask);
    let mut output = vec![0.0; PATCHES * FEATURES];
    for (y, tap) in ys.iter().enumerate() {
        for x in 0..SIDE {
            let patch = y / PATCH * GRID + x / PATCH;
            if !masked[patch] {
                for c in 0..3 {
                    let u = resample(tap, &rows[x * 3 + c..], SIDE * 3);
                    let at = patch * FEATURES + c * PATCH * PATCH + y % PATCH * PATCH + x % PATCH;
                    output[at] = (f32::from(u) / 255.0 - MEAN[c]) / STD[c];
                }
            }
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn center_crop_chw_and_exact_quarter_mask() -> anyhow::Result<()> {
        let mut picture = Picture::new(248, 248, vec![0; 248 * 248 * 3])?;
        picture.rgb[(12 * 248 + 12) * 3 + 1] = 255;
        picture.rgb[(28 * 248 + 28) * 3 + 2] = 255;
        let clean = patches(&picture, None);
        assert!(clean[PATCH * PATCH] > 2.0 && clean[0] < -2.0);
        assert!(clean[(GRID + 1) * FEATURES + 2 * PATCH * PATCH] > 2.0);
        let masked = patches(&picture, Some(99));
        assert_eq!(
            masked
                .as_chunks::<FEATURES>()
                .0
                .iter()
                .filter(|p| p.iter().all(|v| *v == 0.0))
                .count(),
            49
        );
        assert_eq!(hidden(Some(99)), hidden(Some(99)));
        assert_ne!(hidden(Some(99)), hidden(Some(98)));
        Ok(())
    }

    #[test]
    fn extreme_aspect_ratio_is_bounded() -> anyhow::Result<()> {
        let p = Picture::new(8192, 1, vec![255; 8192 * 3])?;
        let patches = patches(&p, None);
        assert!(patches.iter().all(|x| *x > 2.0));
        assert_eq!(patches.len(), PATCHES * FEATURES);
        Ok(())
    }
}
