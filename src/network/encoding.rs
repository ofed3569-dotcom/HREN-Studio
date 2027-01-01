// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Versioned, ordered hashed features for newly trained text experts.
use super::{BINS, data, features, input_size};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const ORDERED_BINS: usize = 2048;
pub(super) const MAX_INPUTS: usize = 2 * ORDERED_BINS;
pub(super) const HISTORY: usize = 16;
const OFFSET_BASIS: u64 = 0xcbf29ce484222325;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Encoding {
    #[default]
    Legacy,
    OrderedV2,
}

impl Encoding {
    pub(super) fn is_legacy(&self) -> bool {
        *self == Self::Legacy
    }

    pub(super) fn inputs(self, kind: &str) -> Result<usize> {
        let legacy = input_size(kind)?;
        Ok(if self.is_legacy() {
            legacy
        } else {
            legacy / BINS * ORDERED_BINS
        })
    }

    pub(super) fn text(self, kind: &str, text: &str) -> Vec<(usize, f32)> {
        if self.is_legacy() {
            features(kind, text)
        } else {
            ordered_text(kind, text)
        }
    }

    pub(super) fn reply(self, text: &str, history: &[&str], position: usize) -> Vec<(usize, f32)> {
        if self.is_legacy() {
            data::reply_input(text, history, position)
        } else {
            ordered_reply(text, history, position)
        }
    }
}

fn update(mut hash: u64, bytes: &[u8]) -> u64 {
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn part(hash: u64, value: &str) -> u64 {
    update(
        update(hash, &(value.len() as u64).to_le_bytes()),
        value.as_bytes(),
    )
}

fn hash_parts<'a>(domain: &str, parts: impl IntoIterator<Item = &'a str>) -> u64 {
    parts.into_iter().fold(part(OFFSET_BASIS, domain), part)
}

fn add(counts: &mut [f32; ORDERED_BINS], hash: u64) {
    let hash = (hash ^ (hash >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    let hash = (hash ^ (hash >> 27)).wrapping_mul(0x94d049bb133111eb);
    let hash = hash ^ (hash >> 31);
    let index = (hash as usize) & (ORDERED_BINS - 1);
    counts[index] += if hash >> 63 == 0 { 1.0 } else { -1.0 };
}

fn normalize(
    result: &mut Vec<(usize, f32)>,
    counts: &[f32; ORDERED_BINS],
    offset: usize,
    channels: f32,
) {
    let squared_norm = counts.iter().map(|value| value * value).sum::<f32>();
    if squared_norm > 0.0 {
        let scale = (channels * squared_norm).sqrt().recip();
        result.extend(counts.iter().enumerate().filter_map(|(index, value)| {
            (*value != 0.0).then_some((offset + index, value * scale))
        }));
    }
}

fn tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut word = String::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            word.extend(ch.to_lowercase());
        } else {
            if !word.is_empty() {
                tokens.push(std::mem::take(&mut word));
            }
            if !ch.is_whitespace() {
                tokens.push(ch.to_lowercase().collect());
            }
        }
    }
    if !word.is_empty() {
        tokens.push(word);
    }
    tokens
}

fn ordered_text(kind: &str, text: &str) -> Vec<(usize, f32)> {
    let words = tokens(text);
    let mut result = Vec::new();
    let channels = if kind == "hybrid" { 2.0 } else { 1.0 };
    if kind != "char" {
        let mut counts = [0.0; ORDERED_BINS];
        let bounded: Vec<_> = std::iter::once("")
            .chain(words.iter().map(String::as_str))
            .chain(std::iter::once(""))
            .collect();
        for width in 1..=3 {
            for gram in bounded.windows(width) {
                add(&mut counts, hash_parts("word", gram.iter().copied()));
            }
        }
        normalize(&mut result, &counts, 0, channels);
    }
    if kind != "word" {
        let mut counts = [0.0; ORDERED_BINS];
        // Unicode scalar n-grams include normalized spaces between tokens.
        // Sentinel values lie outside the valid Unicode range.
        let mut chars = vec![0x110000u32];
        for (i, word) in words.iter().enumerate() {
            if i != 0 {
                chars.push(u32::from(' '));
            }
            chars.extend(word.chars().map(u32::from));
        }
        chars.push(0x110001);
        for width in 2..=5 {
            for gram in chars.windows(width) {
                let hash = gram
                    .iter()
                    .fold(OFFSET_BASIS, |hash, ch| update(hash, &ch.to_le_bytes()));
                add(&mut counts, hash);
            }
        }
        let offset = if kind == "hybrid" { ORDERED_BINS } else { 0 };
        normalize(&mut result, &counts, offset, channels);
    }
    result
}

fn ordered_reply(text: &str, history: &[&str], position: usize) -> Vec<(usize, f32)> {
    let mut result = ordered_text("word", text);
    for (_, value) in &mut result {
        *value *= 0.5f32.sqrt();
    }
    let mut counts = [0.0; ORDERED_BINS];
    add(
        &mut counts,
        update(part(OFFSET_BASIS, "step"), &(position as u64).to_le_bytes()),
    );
    if history.is_empty() {
        add(&mut counts, part(OFFSET_BASIS, "begin"));
    }
    let history = &history[history.len().saturating_sub(HISTORY)..];
    for (lag, word) in history.iter().rev().enumerate() {
        let hash = update(part(OFFSET_BASIS, "previous"), &(lag as u64).to_le_bytes());
        add(&mut counts, part(hash, word));
    }
    for width in 2..=3 {
        for gram in history.windows(width) {
            add(&mut counts, hash_parts("history", gram.iter().copied()));
        }
    }
    normalize(&mut result, &counts, ORDERED_BINS, 2.0);
    result
}

pub(super) fn fingerprint(inputs: usize, features: &[(usize, f32)]) -> u64 {
    let mut hash = update(OFFSET_BASIS, &(inputs as u64).to_le_bytes());
    for &(index, value) in features {
        hash = update(hash, &(index as u64).to_le_bytes());
        hash = update(hash, &value.to_bits().to_le_bytes());
    }
    hash
}

pub(super) fn signal_fingerprint(signals: &BTreeMap<String, f32>) -> u64 {
    let mut hash = OFFSET_BASIS;
    for (name, value) in signals {
        hash = part(hash, name);
        let value = if *value == 0.0 { 0.0 } else { *value };
        hash = update(hash, &value.to_bits().to_le_bytes());
    }
    hash
}
