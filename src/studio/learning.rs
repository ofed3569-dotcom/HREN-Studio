// Copyright (c) 2026-2027 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Prepare self-supervised examples and independent validation groups before training.
use crate::{
    network::{Config, Network, Sample, new_input_fingerprint},
    project::Expert,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

const MAX_EXAMPLES: usize = 20_000;
const MAX_CORPUS_BYTES: usize = 16 * 1024 * 1024;
const UNK: &str = "<unk>";

pub(super) fn classification(kind: &str) -> bool {
    matches!(kind, "word" | "char" | "hybrid" | "signal-classifier")
}

pub(super) fn corpus_source(source: &str) -> bool {
    matches!(source, "self-text" | "self-url" | "self-vtt" | "self-srt")
}

pub(super) fn selected_source(source: &str) -> bool {
    source == "csv"
        || corpus_source(source)
        || matches!(
            source,
            "self-signal"
                | "self-images"
                | "self-frames"
                | "self-video"
                | "image-classes"
                | "deit-classes"
                | "deit-images"
                | "deit-frames"
                | "deit-video"
        )
}

pub(super) struct SelectedData {
    pub kind: String,
    pub source: String,
    pub rows: Vec<Sample>,
    // Equal group numbers denote one image or frame pair, which must stay
    // on the same side of the split even if its patches differ.
    pub groups: Vec<u32>,
}

impl SelectedData {
    pub fn compatible(&self, kind: &str, source: &str) -> bool {
        let text = |value: &str| matches!(value, "word" | "char" | "hybrid");
        self.source == source
            && (self.kind == kind || (source == "csv" && text(&self.kind) && text(kind)))
    }

    pub fn metadata(&self, name: &str) -> Value {
        let mut classes = BTreeMap::<&str, usize>::new();
        if classification(&self.kind) {
            for row in &self.rows {
                *classes.entry(&row.label).or_default() += 1;
            }
        }
        let preview = self
            .rows
            .iter()
            .take(4)
            .map(|row| json!({"text":excerpt(&row.text),"label":excerpt(&row.label)}))
            .collect::<Vec<_>>();
        json!({"name":name,"rows":self.rows.len(),"source":self.source,"preview":preview,
            "classes":classes.into_iter().map(|(label,count)|json!({"label":label,"count":count})).collect::<Vec<_>>(),
            "groups":if self.groups.is_empty(){None}else{Some(self.groups.iter().copied().collect::<BTreeSet<_>>().len())}})
    }
}

fn excerpt(value: &str) -> String {
    let mut chars = value.chars();
    let mut text = chars.by_ref().take(180).collect::<String>();
    if chars.next().is_some() {
        text.push('…');
    }
    text
}

/// Extract disjoint windows from unlabelled text. The model learns to generate
/// the actual continuation of each prefix. Neither a teacher nor labels are required.
pub(super) fn corpus(text: &str) -> Result<Vec<Sample>> {
    ensure!(text.len() <= MAX_CORPUS_BYTES, "self_limit");
    let words = text
        .split_whitespace()
        .filter_map(|word| {
            let token = word
                .trim_matches(|c: char| !c.is_alphanumeric())
                .to_lowercase();
            (!token.is_empty() && token.len() <= 128).then_some(token)
        })
        .collect::<Vec<_>>();
    ensure!(words.len() >= 4, "self_empty");
    let mut samples = Vec::new();
    let mut expanded = 0usize;
    for window in words.chunks(24) {
        if window.len() < 2 {
            continue;
        }
        let prefix = (window.len() / 3).clamp(1, 8);
        expanded += window.len() - prefix + 1;
        ensure!(expanded <= MAX_EXAMPLES, "self_limit");
        samples.push(Sample {
            text: window[..prefix].join(" "),
            label: window[prefix..].join(" "),
        });
    }
    ensure!(!samples.is_empty(), "self_empty");
    Ok(samples)
}

fn mix(mut value: u64) -> u64 {
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

pub(super) struct Split {
    pub training: Vec<Sample>,
    pub validation: Vec<Sample>,
    pub excluded: usize,
}

/// Feature-equivalent prompts and groups stay together. The trailing portion
/// of an ordered sequence is held out, with a gap between the intervals.
pub(super) fn split(
    kind: &str,
    data: &[Sample],
    groups: &[u32],
    source: &str,
    percent: usize,
    seed: u64,
    existing: Option<&Expert>,
) -> Result<Split> {
    ensure!(!data.is_empty() && percent <= 40, "dataset");
    ensure!(groups.is_empty() || groups.len() == data.len(), "dataset");
    let keys = data
        .iter()
        .map(|row| match existing {
            Some(expert) => expert.model.input_fingerprint(&row.text),
            None => new_input_fingerprint(kind, &row.text),
        })
        .collect::<Result<Vec<_>>>()?;
    if classification(kind) {
        let mut labels = BTreeMap::new();
        for (&key, row) in keys.iter().zip(data) {
            if let Some(previous) = labels.insert(key, row.label.as_str()) {
                ensure!(previous == row.label.as_str(), "feature_conflict");
            }
        }
    }
    if percent == 0 {
        return Ok(Split {
            training: data.to_vec(),
            validation: vec![],
            excluded: 0,
        });
    }
    let history = existing.map(Expert::known_exposure).transpose()?;
    let ordered_source = matches!(
        source,
        "self-signal" | "self-frames" | "self-video" | "deit-frames" | "deit-video"
    );
    let mut grouped = BTreeMap::<u64, Vec<usize>>::new();
    for (index, &key) in keys.iter().enumerate() {
        let group = if !groups.is_empty() {
            u64::from(groups[index])
        } else if ordered_source {
            index as u64
        } else {
            key
        };
        grouped.entry(group).or_default().push(index);
    }
    let mut ordered = grouped.into_iter().collect::<Vec<_>>();
    if ordered_source {
        ordered.sort_by_key(|(_, indexes)| indexes[0]);
    } else {
        ordered.sort_by_key(|(key, _)| (mix(*key ^ seed), *key));
    }
    let known = |indexes: &[usize]| {
        history
            .as_ref()
            .is_some_and(|exposure| indexes.iter().any(|&i| exposure.contains(keys[i])))
    };
    // 0: gradient training, 1: held-out validation, 2: boundary/overlap excluded.
    let mut side = vec![0u8; data.len()];
    let target = (data.len() * percent).div_ceil(100).max(1);
    if ordered_source && ordered.len() >= 3 {
        let mut selected = 0usize;
        let mut boundary = ordered.len();
        for i in (2..ordered.len()).rev() {
            if selected >= target {
                break;
            }
            boundary = i;
            let indexes = &ordered[i].1;
            let value = if known(indexes) { 2 } else { 1 };
            for &index in indexes {
                side[index] = value;
            }
            if value == 1 {
                selected += indexes.len();
            }
        }
        if selected > 0 && boundary < ordered.len() {
            for &index in &ordered[boundary - 1].1 {
                side[index] = 2;
            }
        } else {
            side.fill(0);
        }
    } else if !ordered_source && ordered.len() > 1 {
        let mut labels = BTreeMap::<&str, usize>::new();
        if classification(kind) {
            for row in data {
                *labels.entry(&row.label).or_default() += 1;
            }
        }
        let mut selected = 0usize;
        for (_, indexes) in &ordered {
            if selected >= target || selected + indexes.len() >= data.len() || known(indexes) {
                continue;
            }
            let mut group_labels = BTreeMap::<&str, usize>::new();
            if classification(kind) {
                for &index in indexes {
                    *group_labels.entry(&data[index].label).or_default() += 1;
                }
                if group_labels
                    .iter()
                    .any(|(label, count)| labels[label] <= *count)
                {
                    continue;
                }
            }
            for (label, count) in group_labels {
                *labels.get_mut(label).expect("label counted") -= count;
            }
            for &index in indexes {
                side[index] = 1;
            }
            selected += indexes.len();
        }
    }

    // Explicit groups may contain equivalent patches from distinct images.
    // Any group moved into the training set can reveal another overlap.
    let mut train_keys = keys
        .iter()
        .zip(&side)
        .filter_map(|(&key, &s)| (s == 0).then_some(key))
        .collect::<BTreeSet<_>>();
    loop {
        let mut changed = false;
        for (_, indexes) in &ordered {
            if indexes
                .iter()
                .any(|&i| side[i] == 1 && train_keys.contains(&keys[i]))
            {
                for &index in indexes {
                    side[index] = if ordered_source { 2 } else { 0 };
                    if !ordered_source {
                        train_keys.insert(keys[index]);
                    }
                }
                changed = true;
            }
        }
        if !changed {
            break;
        }
    }
    // A supervised reply model's vocabulary must be derived from its training
    // examples. Keep a group in training if its target would be unrepresentable.
    if kind == "reply" && !corpus_source(source) && existing.is_none() {
        let mut tokens = data
            .iter()
            .zip(&side)
            .filter(|(_, s)| **s == 0)
            .flat_map(|(row, _)| row.label.split_whitespace())
            .collect::<BTreeSet<_>>();
        for (_, indexes) in &ordered {
            if indexes.iter().any(|&i| {
                side[i] == 1
                    && data[i]
                        .label
                        .split_whitespace()
                        .any(|token| !tokens.contains(token))
            }) {
                for &index in indexes {
                    side[index] = 0;
                    tokens.extend(data[index].label.split_whitespace());
                }
            }
        }
    }
    let mut result = Split {
        training: vec![],
        validation: vec![],
        excluded: 0,
    };
    for (row, selected) in data.iter().zip(side) {
        match selected {
            0 => result.training.push(row.clone()),
            1 => result.validation.push(row.clone()),
            _ => result.excluded += 1,
        }
    }
    ensure!(!result.training.is_empty(), "dataset");
    Ok(result)
}

/// Derive a bounded word vocabulary only from the training portion. A rare
/// target is represented by the explicit unknown token. The result reports
/// the actual number of mapped targets for transparency in the wizard.
pub(super) fn corpus_vocabulary(
    split: &mut Split,
    existing: Option<&Network>,
) -> Result<(usize, usize)> {
    let mut vocabulary = BTreeSet::<String>::new();
    if let Some(model) = existing {
        vocabulary.extend(model.labels.iter().cloned());
    } else {
        let mut counts = BTreeMap::<String, usize>::new();
        for word in split
            .training
            .iter()
            .flat_map(|row| row.label.split_whitespace())
        {
            *counts.entry(word.to_owned()).or_default() += 1;
        }
        let mut ranked = counts.into_iter().collect::<Vec<_>>();
        ranked.sort_by(|(a, ac), (b, bc)| bc.cmp(ac).then_with(|| a.cmp(b)));
        let training_words = ranked
            .iter()
            .map(|(word, _)| word.as_str())
            .collect::<BTreeSet<_>>();
        let needs_unknown = ranked.len() > 255
            || split
                .validation
                .iter()
                .flat_map(|row| row.label.split_whitespace())
                .any(|word| !training_words.contains(word));
        let keep = if needs_unknown {
            ranked.len().saturating_sub(1).min(254)
        } else {
            ranked.len().min(255)
        };
        vocabulary.extend(ranked.into_iter().take(keep).map(|(word, _)| word));
        if needs_unknown {
            vocabulary.insert(UNK.to_owned());
        }
    }
    let mut mapped = 0;
    let mut total = 0;
    for row in split.training.iter_mut().chain(&mut split.validation) {
        let mut words = Vec::new();
        for word in row.label.split_whitespace() {
            total += 1;
            if vocabulary.contains(word) {
                words.push(word);
            } else {
                ensure!(vocabulary.contains(UNK), "vocab");
                words.push(UNK);
                mapped += 1;
            }
        }
        row.label = words.join(" ");
    }
    Ok((mapped, total))
}

pub(super) fn preset(
    config: &Config,
    profile: &Value,
    rows: usize,
    params: usize,
) -> Result<Config> {
    let mut result = config.clone();
    let (steps, work) = match profile.as_str() {
        None | Some("custom") => return Ok(result),
        Some("fast") => (32usize, 64_000_000usize),
        Some("balanced") => (128, 512_000_000),
        Some("quality") => (384, 2_000_000_000),
        _ => anyhow::bail!("config"),
    };
    let batches = rows.div_ceil(config.batch.saturating_mul(config.accumulation).max(1));
    let work_per_epoch = params.saturating_mul(rows).max(1);
    result.epochs = steps
        .div_ceil(batches.max(1))
        .min((work / work_per_epoch).max(1))
        .clamp(1, 1000);
    result.validate().context("config")?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn corpus_creates_real_continuations_and_a_train_only_vocabulary() -> Result<()> {
        let words = (0..60)
            .flat_map(|i| {
                [
                    format!("topic{i}"),
                    "learn".into(),
                    "local".into(),
                    "expert".into(),
                ]
            })
            .collect::<Vec<_>>()
            .join(" ");
        let rows = corpus(&words)?;
        assert!(
            rows.len() > 1
                && rows
                    .iter()
                    .all(|row| !row.text.is_empty() && !row.label.is_empty())
        );
        let mut data = split("reply", &rows, &[], "self-text", 25, 42, None)?;
        let (_, total) = corpus_vocabulary(&mut data, None)?;
        assert!(total > 0 && !data.training.is_empty() && !data.validation.is_empty());
        Ok(())
    }

    #[test]
    fn image_groups_stay_together_and_ordered_pairs_have_a_gap() -> Result<()> {
        let rows = (0..8)
            .map(|i| Sample {
                text: format!("{{\"x\":{}}}", i as f32 / 10.0),
                label: format!("{{\"x\":{}}}", (i + 1) as f32 / 10.0),
            })
            .collect::<Vec<_>>();
        let groups = [0, 0, 1, 1, 2, 2, 3, 3];
        let result = split("signal", &rows, &groups, "self-frames", 25, 7, None)?;
        assert_eq!(
            (
                result.training.len(),
                result.validation.len(),
                result.excluded
            ),
            (4, 2, 2)
        );
        assert_eq!(result.validation[0].text, rows[6].text);
        Ok(())
    }
}
