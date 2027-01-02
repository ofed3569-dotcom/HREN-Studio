// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Typed training rows and their CSV/JSON representations.
use super::{
    BINS, MAX_CLASS_LABELS, MAX_CSV, MAX_DATA, MAX_LABELS, MAX_ROWS, MAX_TEXT, Network, Sample,
    csv_field, feature_bin, features, parse_csv, validate_dataset, validate_label,
};
use anyhow::{Context, Result, ensure};
use serde::de::{Error, MapAccess, Visitor};
use serde::{Deserialize, Deserializer};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

pub(super) const MAX_SIGNAL_FIELDS: usize = 192;
pub(super) const MAX_REPLY_WORDS: usize = 64;
pub(super) const EOS: &str = "<eos>";
const LEGACY_HISTORY: usize = 3;
const HISTORY: usize = super::encoding::HISTORY;

pub(super) fn is_text_kind(kind: &str) -> bool {
    matches!(kind, "word" | "char" | "hybrid")
}

pub(super) fn validate_field(name: &str) -> Result<()> {
    ensure!(
        !name.is_empty()
            && name.len() <= 64
            && name.trim() == name
            && name != "text"
            && !name.chars().any(char::is_control),
        "Invalid signal field name: {name:?}"
    );
    Ok(())
}

pub(super) fn finite_signal(value: f32) -> Result<()> {
    ensure!(
        value.is_finite() && (-1.0..=1.0).contains(&value),
        "Signals must be finite numbers in [-1, 1]"
    );
    Ok(())
}

fn normalized_number(value: f64) -> Result<f32> {
    ensure!(
        value.is_finite() && (-1.0..=1.0).contains(&value),
        "Signals must be finite numbers in [-1, 1]"
    );
    Ok(value as f32)
}

// Reject duplicate object members instead of silently keeping the last value.
struct SignalMap(BTreeMap<String, f32>);

impl<'de> Deserialize<'de> for SignalMap {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct SignalVisitor;
        impl<'de> Visitor<'de> for SignalVisitor {
            type Value = SignalMap;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("a named object of finite normalized signals")
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut access: A,
            ) -> std::result::Result<SignalMap, A::Error> {
                let mut values = BTreeMap::new();
                while let Some((name, value)) = access.next_entry::<String, f64>()? {
                    validate_field(&name).map_err(A::Error::custom)?;
                    let value = normalized_number(value).map_err(A::Error::custom)?;
                    if values.insert(name, value).is_some() {
                        return Err(A::Error::custom("Duplicate signal field"));
                    }
                    if values.len() > MAX_SIGNAL_FIELDS {
                        return Err(A::Error::custom("Too many signal fields"));
                    }
                }
                if values.is_empty() {
                    return Err(A::Error::custom("Signal object is empty"));
                }
                Ok(SignalMap(values))
            }
        }
        deserializer.deserialize_map(SignalVisitor)
    }
}

pub(super) fn parse_signals(text: &str) -> Result<BTreeMap<String, f32>> {
    ensure!(
        text.len() <= MAX_TEXT,
        "Signal JSON exceeds {MAX_TEXT} UTF-8 bytes"
    );
    Ok(serde_json::from_str::<SignalMap>(text)
        .context("Invalid signal JSON")?
        .0)
}

fn same_fields(values: &BTreeMap<String, f32>, names: &[String]) -> Result<()> {
    ensure!(
        values.keys().eq(names.iter()),
        "Signal fields do not match the model"
    );
    Ok(())
}

pub(super) fn signal_features(
    values: &BTreeMap<String, f32>,
    names: &[String],
) -> Result<Vec<(usize, f32)>> {
    same_fields(values, names)?;
    for &value in values.values() {
        finite_signal(value)?;
    }
    Ok(values
        .values()
        .copied()
        .enumerate()
        .filter(|(_, value)| *value != 0.0)
        .collect())
}

pub(super) fn reply_words(text: &str) -> Result<Vec<&str>> {
    ensure!(
        text.len() <= MAX_TEXT,
        "Response exceeds {MAX_TEXT} UTF-8 bytes"
    );
    let words: Vec<_> = text.split_whitespace().collect();
    ensure!(
        (1..=MAX_REPLY_WORDS).contains(&words.len()),
        "Response must contain 1 to {MAX_REPLY_WORDS} tokens"
    );
    for &word in &words {
        validate_label(word)?;
        ensure!(word != EOS, "Response contains the reserved end token");
    }
    Ok(words)
}

pub(super) fn reply_input(prompt: &str, history: &[&str], position: usize) -> Vec<(usize, f32)> {
    // Separate prompt and autoregressive context channels, with equal norm when
    // both are nonzero. Token identity in the context also includes punctuation.
    let scale = 0.5f32.sqrt();
    let mut result = features("word", prompt);
    for (_, value) in &mut result {
        *value *= scale;
    }
    let mut counts = BTreeMap::<usize, f32>::new();
    let mut add = |token: &str| {
        let index = feature_bin(&token.chars().collect::<Vec<_>>());
        *counts.entry(index).or_default() += 1.0;
    };
    add(&format!("step{position}"));
    if history.is_empty() {
        add("begin");
    }
    for (lag, word) in history.iter().rev().take(LEGACY_HISTORY).enumerate() {
        add(&format!("previous{lag}:{word}"));
    }
    let norm = counts
        .values()
        .map(|value| value * value)
        .sum::<f32>()
        .sqrt();
    result.extend(
        counts
            .into_iter()
            .map(|(index, count)| (BINS + index, count * scale / norm)),
    );
    result
}

fn raw_row(sample: &Sample, row: usize, bytes: &mut usize) -> Result<()> {
    ensure!(
        !sample.text.trim().is_empty() && sample.text.len() <= MAX_TEXT,
        "Sample {row} has empty or oversized input"
    );
    ensure!(
        !sample.label.trim().is_empty() && sample.label.len() <= MAX_TEXT,
        "Sample {row} has empty or oversized target"
    );
    *bytes += sample.text.len() + sample.label.len();
    ensure!(*bytes <= MAX_DATA, "Dataset exceeds {MAX_DATA} bytes");
    Ok(())
}

fn count_rows(samples: &[Sample]) -> Result<()> {
    ensure!(
        (1..=MAX_ROWS).contains(&samples.len()),
        "Dataset must contain 1 to {MAX_ROWS} samples"
    );
    Ok(())
}

pub(super) struct Schema {
    pub(super) inputs: Vec<String>,
    pub(super) labels: Vec<String>,
    pub(super) rows: usize,
}

pub(super) fn schema(kind: &str, samples: &[Sample]) -> Result<Schema> {
    if is_text_kind(kind) {
        return Ok(Schema {
            inputs: vec![],
            labels: validate_dataset(samples)?
                .into_iter()
                .map(str::to_owned)
                .collect(),
            rows: samples.len(),
        });
    }
    ensure!(
        matches!(kind, "signal" | "signal-classifier" | "reply"),
        "Unsupported feature kind"
    );
    count_rows(samples)?;
    let mut inputs = Vec::new();
    let mut output_fields = Vec::new();
    let mut labels = BTreeSet::new();
    let mut bytes = 0;
    let mut rows = 0;
    for (i, sample) in samples.iter().enumerate() {
        raw_row(sample, i + 1, &mut bytes)?;
        if kind == "reply" {
            let words = reply_words(&sample.label)?;
            rows += words.len() + 1;
            ensure!(
                rows <= MAX_ROWS,
                "Reply dataset exceeds {MAX_ROWS} next-token rows"
            );
            labels.extend(words.into_iter().map(str::to_owned));
            labels.insert(EOS.into());
            ensure!(
                labels.len() <= MAX_LABELS,
                "Reply vocabulary exceeds {MAX_LABELS} tokens including EOS"
            );
        } else {
            let values = parse_signals(&sample.text)?;
            if i == 0 {
                inputs = values.keys().cloned().collect();
            } else {
                same_fields(&values, &inputs)?;
            }
            if kind == "signal" {
                let outputs = parse_signals(&sample.label)?;
                if i == 0 {
                    output_fields = outputs.keys().cloned().collect();
                } else {
                    same_fields(&outputs, &output_fields)?;
                }
            } else {
                // A numerical classifier exposes its class names as channels.
                validate_field(&sample.label)?;
                labels.insert(sample.label.clone());
                ensure!(
                    labels.len() <= MAX_CLASS_LABELS,
                    "Dataset exceeds {MAX_CLASS_LABELS} classes"
                );
            }
            rows += 1;
        }
    }
    Ok(Schema {
        inputs,
        labels: if kind == "signal" {
            output_fields
        } else {
            labels.into_iter().collect()
        },
        rows,
    })
}

pub(super) enum Target {
    Class(usize),
    Values(Vec<f32>),
}

enum Input<'a> {
    Text(&'a str),
    Numeric(Vec<(usize, f32)>),
    Reply {
        prompt: &'a str,
        history: Box<[&'a str]>,
        position: usize,
    },
}

pub(super) struct Row<'a> {
    input: Input<'a>,
    pub(super) target: Target,
}

impl Row<'_> {
    pub(super) fn features(&self, model: &Network) -> Vec<(usize, f32)> {
        match &self.input {
            Input::Text(text) => model.feature_encoding.text(&model.kind, text),
            Input::Numeric(values) => values.clone(),
            Input::Reply {
                prompt,
                history,
                position,
            } => model.feature_encoding.reply(prompt, history, *position),
        }
    }
}

fn label_index(model: &Network, label: &str) -> Result<usize> {
    model
        .labels
        .binary_search_by(|known| known.as_str().cmp(label))
        .map_err(|_| anyhow::anyhow!("Unknown label in training data: {label}"))
}

pub(super) fn check_schema(model: &Network, schema: &Schema) -> Result<()> {
    ensure!(
        schema.inputs.as_slice() == model.input_names(),
        "Signal fields do not match the model"
    );
    if model.is_regression() {
        ensure!(
            schema.labels == model.labels,
            "Signal output fields do not match the model"
        );
    } else {
        for label in &schema.labels {
            label_index(model, label)?;
        }
    }
    Ok(())
}

pub(super) fn prepare<'a>(model: &Network, samples: &'a [Sample]) -> Result<Vec<Row<'a>>> {
    let schema = schema(&model.kind, samples)?;
    check_schema(model, &schema)?;
    let mut rows = Vec::with_capacity(schema.rows);
    for sample in samples {
        if model.is_reply() {
            let words = reply_words(&sample.label)?;
            for position in 0..=words.len() {
                let start = position.saturating_sub(HISTORY);
                let token = words.get(position).copied().unwrap_or(EOS);
                rows.push(Row {
                    input: Input::Reply {
                        prompt: &sample.text,
                        history: Box::from(&words[start..position]),
                        position,
                    },
                    target: Target::Class(label_index(model, token)?),
                });
            }
        } else if model.is_signal() {
            let values = parse_signals(&sample.text)?;
            let target = if model.is_regression() {
                Target::Values(parse_signals(&sample.label)?.into_values().collect())
            } else {
                Target::Class(label_index(model, &sample.label)?)
            };
            rows.push(Row {
                input: Input::Numeric(signal_features(&values, model.input_names())?),
                target,
            });
        } else {
            rows.push(Row {
                input: Input::Text(&sample.text),
                target: Target::Class(label_index(model, &sample.label)?),
            });
        }
    }
    Ok(rows)
}

fn csv_row(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    row: usize,
) -> Result<Vec<String>> {
    let mut fields = Vec::new();
    loop {
        ensure!(
            fields.len() < 2 * MAX_SIGNAL_FIELDS,
            "CSV record {row} has too many fields"
        );
        let (field, delimiter) = csv_field(chars, row, MAX_TEXT)?;
        fields.push(field);
        if delimiter != Some(',') {
            return Ok(fields);
        }
    }
}

fn parse_number(value: &str) -> Result<f32> {
    let value = value
        .trim()
        .parse::<f64>()
        .context("Invalid signal value")?;
    normalized_number(value)
}

fn named_columns(headers: &[String], prefix: &str) -> Result<Vec<String>> {
    let mut seen = BTreeSet::new();
    let mut names = Vec::new();
    for header in headers {
        let name = header
            .strip_prefix(prefix)
            .context("Invalid signal CSV header")?;
        validate_field(name)?;
        ensure!(seen.insert(name), "Duplicate signal CSV field");
        names.push(name.to_owned());
    }
    ensure!(
        (1..=MAX_SIGNAL_FIELDS).contains(&names.len()),
        "Invalid number of signal CSV fields"
    );
    Ok(names)
}

fn row_object(names: &[String], values: &[String]) -> Result<String> {
    let mut map = BTreeMap::new();
    for (name, value) in names.iter().zip(values) {
        map.insert(name, parse_number(value)?);
    }
    Ok(serde_json::to_string(&map)?)
}

/// Convert consecutive normalized observations into next-observation pairs.
pub fn parse_sequence_csv(text: &str) -> Result<Vec<Sample>> {
    ensure!(text.len() <= MAX_CSV, "CSV exceeds {MAX_CSV} UTF-8 bytes");
    let mut chars = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .chars()
        .peekable();
    let headers = csv_row(&mut chars, 1)?;
    let names = named_columns(&headers, "")?;
    let mut previous: Option<String> = None;
    let mut samples = Vec::new();
    let mut bytes = 0;
    while chars.peek().is_some() {
        ensure!(
            samples.len() < MAX_ROWS,
            "Sequence exceeds {} observations",
            MAX_ROWS + 1
        );
        let row = samples.len() + 2 + usize::from(previous.is_some());
        let fields = csv_row(&mut chars, row)?;
        ensure!(
            fields.len() == headers.len(),
            "CSV record {row} has an invalid number of fields"
        );
        let current = row_object(&names, &fields)?;
        if let Some(text) = previous.replace(current.clone()) {
            let sample = Sample {
                text,
                label: current,
            };
            raw_row(&sample, samples.len() + 1, &mut bytes)?;
            samples.push(sample);
        }
    }
    ensure!(
        !samples.is_empty(),
        "Sequence requires at least two observations"
    );
    schema("signal", &samples)?;
    Ok(samples)
}

/// Decode kind-specific training data. Numeric examples use canonical JSON
/// objects in the existing Sample fields; names in each object are sorted.
pub fn parse_training_csv(text: &str, kind: &str) -> Result<Vec<Sample>> {
    if is_text_kind(kind) {
        return parse_csv(text);
    }
    ensure!(
        matches!(kind, "signal" | "signal-classifier" | "reply"),
        "Unsupported feature kind"
    );
    ensure!(text.len() <= MAX_CSV, "CSV exceeds {MAX_CSV} UTF-8 bytes");
    let mut chars = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .chars()
        .peekable();
    let headers = csv_row(&mut chars, 1)?;
    let (inputs, outputs) = if kind == "reply" {
        ensure!(
            headers == ["text", "response"],
            "CSV header must be text,response"
        );
        (vec![], vec![])
    } else {
        let split = headers
            .iter()
            .take_while(|header| header.starts_with("in:"))
            .count();
        let inputs = named_columns(&headers[..split], "in:")?;
        let outputs = if kind == "signal" {
            named_columns(&headers[split..], "out:")?
        } else {
            ensure!(
                headers[split..] == ["label"],
                "Signal classifier CSV must end with label"
            );
            vec![]
        };
        (inputs, outputs)
    };
    let mut samples = Vec::new();
    let mut bytes = 0;
    while chars.peek().is_some() {
        ensure!(
            samples.len() < MAX_ROWS,
            "Dataset exceeds {MAX_ROWS} samples"
        );
        let row = samples.len() + 2;
        let fields = csv_row(&mut chars, row)?;
        ensure!(
            fields.len() == headers.len(),
            "CSV record {row} has an invalid number of fields"
        );
        let sample = if kind == "reply" {
            Sample {
                text: fields[0].clone(),
                label: fields[1].clone(),
            }
        } else {
            let split = inputs.len();
            Sample {
                text: row_object(&inputs, &fields[..split])?,
                label: if kind == "signal" {
                    row_object(&outputs, &fields[split..])?
                } else {
                    fields[split].clone()
                },
            }
        };
        raw_row(&sample, row - 1, &mut bytes)?;
        samples.push(sample);
    }
    schema(kind, &samples)?;
    Ok(samples)
}
