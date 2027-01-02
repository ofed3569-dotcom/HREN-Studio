// Copyright (c) 2027 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Frozen, non-distilled DeiT Tiny. Only the pinned checkpoint is accepted.
use super::{DIM, PATCHES, Picture, pixels};
use anyhow::{Context, Result, ensure};
use serde::Deserialize;
use std::collections::BTreeMap;

const SEQ: usize = PATCHES + 1;
const HEAD: usize = DIM / 3;

#[derive(Deserialize)]
struct Tensor {
    dtype: String,
    shape: Vec<usize>,
    data_offsets: [usize; 2],
}

struct Weights<'a> {
    tensors: BTreeMap<String, Tensor>,
    bytes: &'a [u8],
}

impl<'a> Weights<'a> {
    fn parse(bytes: &'a [u8]) -> Result<Self> {
        let header = bytes.get(..8).context("vision_weights")?;
        let len = usize::try_from(u64::from_le_bytes(header.try_into()?))?;
        ensure!(
            len <= 1024 * 1024 && len <= bytes.len() - 8,
            "vision_weights"
        );
        Ok(Self {
            tensors: serde_json::from_slice(&bytes[8..8 + len])?,
            bytes: &bytes[8 + len..],
        })
    }

    fn get(&self, name: &str, shape: &[usize]) -> Result<Vec<f32>> {
        let t = self.tensors.get(name).context("vision_weights")?;
        ensure!(t.dtype == "F32" && t.shape == shape, "vision_weights");
        let [a, b] = t.data_offsets;
        let bytes = self.bytes.get(a..b).context("vision_weights")?;
        ensure!(
            bytes.len() == shape.iter().product::<usize>() * 4,
            "vision_weights"
        );
        let values: Vec<_> = bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|p| f32::from_le_bytes(*p))
            .collect();
        ensure!(values.iter().all(|v| v.is_finite()), "vision_weights");
        Ok(values)
    }

    fn layer(&self, name: &str, shape: &[usize]) -> Result<Layer> {
        Ok(Layer {
            weight: self.get(&format!("{name}.weight"), shape)?,
            bias: self.get(&format!("{name}.bias"), &shape[..1])?,
        })
    }
}

// A and C are row-major. The second operand is either [k,n] or a
// row-major [n,k] weight/key matrix, used transposed without copying.
fn product(a: &[f32], b: &[f32], k: usize, transpose: bool) -> Vec<f32> {
    assert!(k > 0 && a.len().is_multiple_of(k) && b.len().is_multiple_of(k));
    let (m, n) = (a.len() / k, b.len() / k);
    let mut out = vec![0.0; m.checked_mul(n).unwrap()];
    let (br, bc) = if transpose {
        (1, k as isize)
    } else {
        (n as isize, 1)
    };
    // SAFETY: shared contiguous operands contain exactly m*k and k*n
    // elements. C is a new allocation with m disjoint rows of n elements.
    unsafe {
        matrixmultiply::sgemm(
            m,
            k,
            n,
            1.0,
            a.as_ptr(),
            k as isize,
            1,
            b.as_ptr(),
            br,
            bc,
            0.0,
            out.as_mut_ptr(),
            n as isize,
            1,
        );
    }
    out
}

struct Layer {
    weight: Vec<f32>,
    bias: Vec<f32>,
}

impl Layer {
    fn linear(&self, x: &[f32]) -> Vec<f32> {
        let n = self.bias.len();
        let mut y = product(x, &self.weight, self.weight.len() / n, true);
        for row in y.chunks_exact_mut(n) {
            for (v, b) in row.iter_mut().zip(&self.bias) {
                *v += b;
            }
        }
        y
    }

    fn normalize(&self, x: &[f32]) -> Vec<f32> {
        let mut y = x.to_vec();
        for row in y.as_chunks_mut::<DIM>().0 {
            let mean = row.iter().sum::<f32>() / DIM as f32;
            let var = row.iter().map(|x| (x - mean) * (x - mean)).sum::<f32>() / DIM as f32;
            let inv = (var + 1e-6).sqrt().recip();
            for ((v, w), b) in row.iter_mut().zip(&self.weight).zip(&self.bias) {
                *v = (*v - mean) * inv * w + b;
            }
        }
        y
    }
}

fn attend(qkv: &[f32]) -> Vec<f32> {
    let mut output = vec![0.0; SEQ * DIM];
    let mut part = vec![0.0; 3 * SEQ * HEAD];
    for start in (0..DIM).step_by(HEAD) {
        for (i, row) in qkv.as_chunks::<{ 3 * DIM }>().0.iter().enumerate() {
            for j in 0..3 {
                let base = (j * SEQ + i) * HEAD;
                let col = j * DIM + start;
                part[base..base + HEAD].copy_from_slice(&row[col..col + HEAD]);
            }
        }
        let (q, kv) = part.split_at(SEQ * HEAD);
        let (k, v) = kv.split_at(SEQ * HEAD);
        let mut scores = product(q, k, HEAD, true);
        for row in scores.as_chunks_mut::<SEQ>().0 {
            let max = row.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let mut sum = 0.0;
            for x in row.iter_mut() {
                *x = ((*x - max) * 0.125).exp();
                sum += *x;
            }
            for x in row {
                *x /= sum;
            }
        }
        let context = product(&scores, v, SEQ, false);
        for (row, head) in output
            .as_chunks_mut::<DIM>()
            .0
            .iter_mut()
            .zip(context.as_chunks::<HEAD>().0)
        {
            row[start..start + HEAD].copy_from_slice(head);
        }
    }
    output
}

struct Block {
    first: Layer,
    qkv: Layer,
    project: Layer,
    second: Layer,
    expand: Layer,
    contract: Layer,
}

impl Block {
    fn load(weights: &Weights<'_>, i: usize) -> Result<Self> {
        let layer =
            |name: &str, shape: &[usize]| weights.layer(&format!("blocks.{i}.{name}"), shape);
        Ok(Self {
            first: layer("norm1", &[DIM])?,
            qkv: layer("attn.qkv", &[3 * DIM, DIM])?,
            project: layer("attn.proj", &[DIM, DIM])?,
            second: layer("norm2", &[DIM])?,
            expand: layer("mlp.fc1", &[4 * DIM, DIM])?,
            contract: layer("mlp.fc2", &[DIM, 4 * DIM])?,
        })
    }

    fn forward(&self, state: &mut [f32]) {
        let qkv = self.qkv.linear(&self.first.normalize(state));
        let attention = self.project.linear(&attend(&qkv));
        for (x, a) in state.iter_mut().zip(attention) {
            *x += a;
        }
        let mut hidden = self.expand.linear(&self.second.normalize(state));
        for v in &mut hidden {
            *v *= 0.5 * (1.0 + libm::erff(*v * std::f32::consts::FRAC_1_SQRT_2));
        }
        for (x, a) in state.iter_mut().zip(self.contract.linear(&hidden)) {
            *x += a;
        }
    }
}

pub(in crate::studio) struct Encoder {
    patch: Layer,
    cls: Vec<f32>,
    position: Vec<f32>,
    blocks: Vec<Block>,
    norm: Layer,
}

impl Encoder {
    pub(super) fn load(verified: &[u8]) -> Result<Self> {
        let w = Weights::parse(verified)?;
        Ok(Self {
            patch: w.layer("patch_embed.proj", &[DIM, 3, 16, 16])?,
            cls: w.get("cls_token", &[1, 1, DIM])?,
            position: w.get("pos_embed", &[1, SEQ, DIM])?,
            blocks: (0..12).map(|i| Block::load(&w, i)).collect::<Result<_>>()?,
            norm: w.layer("norm", &[DIM])?,
        })
    }

    pub(super) fn forward(&self, picture: &Picture, mask: Option<u64>) -> Result<Vec<f32>> {
        let patches = pixels::patches(picture, mask);
        let mut state = self.position.clone();
        let tokens = self.patch.linear(&patches);
        for (x, embedding) in state.iter_mut().zip(self.cls.iter().chain(&tokens)) {
            *x += embedding;
        }
        for layer in &self.blocks {
            layer.forward(&mut state);
        }
        let result = self.norm.normalize(&state);
        ensure!(result.iter().all(|v| v.is_finite()), "vision_compute");
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn product_respects_weight_layout_and_heads() {
        let a = [1., 2., 3., 4., 5., 6.];
        assert_eq!(
            product(&a, &[1., 2., 3., 4., 5., 6.], 3, true),
            [14., 32., 32., 77.]
        );
        assert_eq!(
            product(&a, &[1., 4., 2., 5., 3., 6.], 3, false),
            [14., 32., 32., 77.]
        );
        let mut qkv = vec![0.; SEQ * 3 * DIM];
        for (i, row) in qkv.as_chunks_mut::<{ 3 * DIM }>().0.iter_mut().enumerate() {
            for j in 0..DIM {
                row[2 * DIM + j] = (i + j) as f32;
            }
        }
        for row in attend(&qkv).as_chunks::<DIM>().0 {
            for (j, &v) in row.iter().enumerate() {
                assert!((v - (98 + j) as f32).abs() < 0.001);
            }
        }
    }

    #[test]
    fn malformed_headers_do_not_panic() {
        for b in [&[][..], &[255; 8], &[0; 32]] {
            assert!(Weights::parse(b).is_err());
        }
        let mut blob = vec![0; 8];
        let h = br#"{"x":{"dtype":"F32","shape":[2],"data_offsets":[0,8]}}"#;
        blob.copy_from_slice(&(h.len() as u64).to_le_bytes());
        blob.extend_from_slice(h);
        assert!(Weights::parse(&blob).unwrap().get("x", &[2]).is_err());
    }
}
