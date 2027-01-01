// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::mem::size_of;

mod architecture;
use architecture::Layout;
pub use architecture::{
    Activation, Architecture, Family, MAX_LAYERS, MAX_PARAMS, MAX_WIDTH, ModelEstimate,
    parameter_storage_bound,
};
mod data;
mod encoding;
use encoding::Encoding;
mod packed;
pub use data::{parse_sequence_csv, parse_training_csv};
mod device;
pub(crate) use device::Trainer;
#[cfg(windows)]
mod gpu;
pub mod mixture;
#[cfg(test)]
mod types_tests;

const LEGACY_FORMAT_VERSION: u32 = 1;
const FORMAT_VERSION: u32 = 2;
const TRAINING_FORMAT_VERSION: u32 = 3;
const BINS: usize = 256;
const HIDDEN: usize = 32;
const MAX_CLASS_LABELS: usize = 64;
const MAX_LABELS: usize = 256;
const MAX_ROWS: usize = 20_000;
const MAX_TEXT: usize = 16 * 1024;
const MAX_LABEL: usize = 128;
const MAX_DATA: usize = 16 * 1024 * 1024;
const MAX_CSV: usize = 36 * 1024 * 1024;
const MAX_EPOCHS: usize = 1_000;
pub(crate) const MAX_TOTAL_EPOCHS: usize = 100_000;
const MAX_BATCH: usize = 1_024;
const MAX_WEIGHT: f32 = 10_000.0;
const MAX_MOMENT: f32 = 1.0e12;
const BETA1: f32 = 0.9;
const BETA2: f32 = 0.999;
const EPSILON: f32 = 1.0e-8;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Sample {
    pub text: String,
    pub label: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Config {
    pub epochs: usize,
    pub batch: usize,
    pub rate: f32,
    pub optimizer: String,
    pub accumulation: usize,
    pub checkpoint: usize,
}

impl Config {
    pub fn validate(&self) -> Result<()> {
        ensure!(
            (1..=MAX_EPOCHS).contains(&self.epochs),
            "Epochs must be between 1 and {MAX_EPOCHS}"
        );
        ensure!(
            (1..=MAX_BATCH).contains(&self.batch),
            "Batch size must be between 1 and {MAX_BATCH}"
        );
        ensure!(
            (1..=MAX_BATCH).contains(&self.accumulation),
            "Accumulation must be between 1 and {MAX_BATCH}"
        );
        ensure!(
            self.rate.is_finite() && self.rate > 0.0 && self.rate <= 1.0,
            "Learning rate must be greater than 0 and at most 1"
        );
        ensure!(
            matches!(self.optimizer.as_str(), "adam" | "sgd"),
            "Optimizer must be adam or sgd"
        );
        ensure!(
            self.checkpoint <= MAX_EPOCHS,
            "Checkpoint interval must be between 0 and {MAX_EPOCHS}"
        );
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Network {
    #[serde(deserialize_with = "packed::deserialize_labels")]
    pub labels: Vec<String>,
    pub kind: String,
    pub epochs: usize,
    pub loss: Option<f32>,
    version: u32,
    #[serde(with = "packed")]
    weights: Vec<f32>,
    #[serde(with = "packed")]
    first_moment: Vec<f32>,
    #[serde(with = "packed")]
    second_moment: Vec<f32>,
    adam_steps: u64,
    rng_state: u64,
    #[serde(default = "default_width", skip_serializing_if = "is_default_width")]
    width: usize,
    #[serde(
        default,
        skip_serializing_if = "Vec::is_empty",
        deserialize_with = "packed::deserialize_input_names"
    )]
    input_names: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    architecture: Option<Architecture>,
    #[serde(default, skip_serializing_if = "Encoding::is_legacy")]
    feature_encoding: Encoding,
    #[serde(default, skip_serializing_if = "is_false")]
    stable_updates: bool,
}

fn is_false(value: &bool) -> bool {
    !*value
}

/// Metrics measured with fixed weights across a complete dataset.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Assessment {
    pub rows: usize,
    pub loss: f32,
    pub accuracy: Option<f32>,
    pub mae: Option<f32>,
    pub rmse: Option<f32>,
}

fn training_encoding(kind: &str) -> Encoding {
    if matches!(kind, "signal" | "signal-classifier") {
        Encoding::Legacy
    } else {
        Encoding::OrderedV2
    }
}

/// Fingerprint the actual input encoding of a new training model.
pub fn new_input_fingerprint(kind: &str, text: &str) -> Result<u64> {
    ensure!(
        text.len() <= MAX_TEXT,
        "Input exceeds {MAX_TEXT} UTF-8 bytes"
    );
    if matches!(kind, "signal" | "signal-classifier") {
        return Ok(encoding::signal_fingerprint(&data::parse_signals(text)?));
    }
    let encoding = training_encoding(kind);
    let inputs = encoding.inputs(kind)?;
    let features = if kind == "reply" {
        encoding.reply(text, &[], 0)
    } else {
        encoding.text(kind, text)
    };
    Ok(encoding::fingerprint(inputs, &features))
}

/// Effective learning rate for the stable policy. Adam's approximately
/// sign-sized first step can otherwise move a wide output logit by O(width).
pub fn stable_rate(architecture: &Architecture, config: &Config) -> f32 {
    if config.optimizer != "adam" {
        return config.rate;
    }
    let width = architecture
        .layers
        .iter()
        .copied()
        .max()
        .unwrap_or(1)
        .max(1);
    let depth = architecture.layers.len().max(1);
    let cap = 0.01 * (128.0 / width as f32).min(1.0) / (depth as f32).sqrt();
    config.rate.min(cap)
}

fn default_width() -> usize {
    HIDDEN
}

fn is_default_width(width: &usize) -> bool {
    *width == HIDDEN
}

fn zeros(len: usize) -> Result<Vec<f32>> {
    let mut values = Vec::new();
    values.try_reserve_exact(len).context("memory")?;
    values.resize(len, 0.0);
    Ok(values)
}

fn copy_values(source: &[f32]) -> Result<Vec<f32>> {
    let mut values = Vec::new();
    values.try_reserve_exact(source.len()).context("memory")?;
    values.extend_from_slice(source);
    Ok(values)
}

fn check_cancel(stop: &impl Fn() -> bool) -> Result<()> {
    ensure!(!stop(), "cancelled");
    Ok(())
}

fn input_size(kind: &str) -> Result<usize> {
    match kind {
        "word" | "char" => Ok(BINS),
        "hybrid" | "reply" => Ok(2 * BINS),
        _ => bail!("Unsupported text feature kind"),
    }
}

fn validate_label(label: &str) -> Result<()> {
    ensure!(
        label.len() <= MAX_LABEL,
        "Label exceeds {MAX_LABEL} UTF-8 bytes"
    );
    ensure!(!label.trim().is_empty(), "Label is empty");
    ensure!(
        !label.chars().any(char::is_control),
        "Label contains a control character"
    );
    Ok(())
}

fn validate_dataset(samples: &[Sample]) -> Result<BTreeSet<&str>> {
    ensure!(!samples.is_empty(), "Dataset is empty");
    ensure!(
        samples.len() <= MAX_ROWS,
        "Dataset exceeds {MAX_ROWS} samples"
    );
    let mut labels = BTreeSet::new();
    let mut bytes = 0;
    for (i, sample) in samples.iter().enumerate() {
        validate_sample(sample, i + 1, &mut bytes)?;
        labels.insert(sample.label.as_str());
        ensure!(
            labels.len() <= MAX_CLASS_LABELS,
            "Dataset exceeds {MAX_CLASS_LABELS} distinct labels"
        );
    }
    Ok(labels)
}

fn validate_sample(sample: &Sample, row: usize, bytes: &mut usize) -> Result<()> {
    ensure!(
        sample.text.len() <= MAX_TEXT,
        "Sample {row} exceeds {MAX_TEXT} UTF-8 bytes of text"
    );
    ensure!(
        !sample.text.trim().is_empty(),
        "Sample {row} has empty text"
    );
    validate_label(&sample.label).map_err(|error| anyhow::anyhow!("Sample {row}: {error}"))?;
    *bytes += sample.text.len() + sample.label.len();
    ensure!(
        *bytes <= MAX_DATA,
        "Dataset exceeds {MAX_DATA} bytes of text and labels"
    );
    Ok(())
}

// SplitMix64 is specified here so initialization and epoch order survive serialization.
pub(crate) fn random(state: &mut u64) -> u64 {
    *state = state.wrapping_add(0x9e3779b97f4a7c15);
    let mut value = *state;
    value = (value ^ (value >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94d049bb133111eb);
    value ^ (value >> 31)
}

fn uniform_weight(state: &mut u64, bound: f32) -> f32 {
    let unit = (random(state) >> 40) as f32 / 16_777_216.0;
    (2.0 * unit - 1.0) * bound
}

fn feature_bin(chars: &[char]) -> usize {
    // FNV-1a on little-endian Unicode scalar values, independent of platform and locale.
    let mut hash = 0xcbf29ce484222325u64;
    for &ch in chars {
        for byte in (ch as u32).to_le_bytes() {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x100000001b3);
        }
    }
    // Fold the high bits into the low bits before reducing to a power of two.
    ((hash ^ (hash >> 32) ^ (hash >> 16)) % BINS as u64) as usize
}

fn count_word(word: &[char], use_words: bool, use_chars: bool, counts: &mut [f32]) {
    if word.is_empty() {
        return;
    }
    if use_words {
        counts[feature_bin(word)] += 1.0;
    }
    if use_chars {
        let offset = if use_words { BINS } else { 0 };
        let mut bounded = Vec::with_capacity(word.len() + 2);
        bounded.push('^');
        bounded.extend_from_slice(word);
        bounded.push('$');
        for width in 2..=4 {
            for gram in bounded.windows(width) {
                counts[offset + feature_bin(gram)] += 1.0;
            }
        }
    }
}

fn features(kind: &str, text: &str) -> Vec<(usize, f32)> {
    let use_words = kind != "char";
    let use_chars = kind != "word";
    let mut counts = [0.0; 2 * BINS];
    let mut word = Vec::new();
    for ch in text.chars() {
        if ch.is_alphanumeric() {
            word.extend(ch.to_lowercase());
        } else {
            count_word(&word, use_words, use_chars, &mut counts);
            word.clear();
        }
    }
    count_word(&word, use_words, use_chars, &mut counts);

    let channels = if use_words && use_chars { 2 } else { 1 };
    let mut result = Vec::new();
    for channel in 0..channels {
        let offset = channel * BINS;
        let bins = &counts[offset..offset + BINS];
        let squared_norm: f32 = bins.iter().map(|value| value * value).sum();
        if squared_norm > 0.0 {
            let scale = (squared_norm * channels as f32).sqrt().recip();
            for (index, &value) in bins.iter().enumerate() {
                if value != 0.0 {
                    result.push((offset + index, value * scale));
                }
            }
        }
    }
    result
}

#[derive(Clone)]
struct LayerState {
    activated: Vec<f32>,
    residual_output: Option<Vec<f32>>,
}

impl LayerState {
    fn values(&self) -> &[f32] {
        self.residual_output.as_deref().unwrap_or(&self.activated)
    }
}

#[derive(Clone)]
struct Forward {
    states: Vec<LayerState>,
    scores: [f32; MAX_LABELS],
    probabilities: [f32; MAX_LABELS],
    max_score: f32,
    log_sum: f32,
}

fn softmax(scores: &[f32], probabilities: &mut [f32]) -> (f32, f32) {
    let max_score = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut sum = 0.0;
    for (&score, probability) in scores.iter().zip(probabilities.iter_mut()) {
        *probability = (score - max_score).exp();
        sum += *probability;
    }
    for probability in probabilities {
        *probability /= sum;
    }
    (max_score, sum.ln())
}

impl Network {
    pub fn new(kind: &str, samples: &[Sample], seed: u64) -> Result<Self> {
        Self::new_sized(kind, samples, seed, HIDDEN)
    }

    pub fn new_sized(kind: &str, samples: &[Sample], seed: u64, width: usize) -> Result<Self> {
        Self::new_architecture(kind, samples, seed, Architecture::dense_tanh(width))
    }

    pub fn new_architecture(
        kind: &str,
        samples: &[Sample],
        seed: u64,
        architecture: Architecture,
    ) -> Result<Self> {
        let (schema, layout) = Self::schema_layout(kind, samples, &architecture, Encoding::Legacy)?;
        Self::initialize_layout(
            kind,
            schema.labels,
            schema.inputs,
            seed,
            architecture,
            &layout,
        )
    }

    pub fn estimate(
        kind: &str,
        samples: &[Sample],
        architecture: &Architecture,
    ) -> Result<ModelEstimate> {
        let (schema, layout) = Self::schema_layout(kind, samples, architecture, Encoding::Legacy)?;
        Ok(layout.estimate(schema.rows))
    }

    /// Create an expert with the ordered input encoding and width-aware updates.
    pub fn new_training_architecture(
        kind: &str,
        samples: &[Sample],
        seed: u64,
        architecture: Architecture,
    ) -> Result<Self> {
        let encoding = training_encoding(kind);
        let (schema, layout) = Self::schema_layout(kind, samples, &architecture, encoding)?;
        let mut model = Self::initialize_layout(
            kind,
            schema.labels,
            schema.inputs,
            seed,
            architecture,
            &layout,
        )?;
        model.feature_encoding = encoding;
        model.enable_stable_updates();
        Ok(model)
    }

    pub fn estimate_training(
        kind: &str,
        samples: &[Sample],
        architecture: &Architecture,
    ) -> Result<ModelEstimate> {
        let (schema, layout) =
            Self::schema_layout(kind, samples, architecture, training_encoding(kind))?;
        Ok(layout.estimate(schema.rows))
    }

    /// Opt in to stable updates without altering the input encoding or weights.
    pub fn enable_stable_updates(&mut self) {
        self.architecture = Some(self.architecture());
        self.width = HIDDEN;
        self.version = TRAINING_FORMAT_VERSION;
        self.stable_updates = true;
    }

    pub fn effective_rate(&self, config: &Config) -> f32 {
        if self.stable_updates {
            stable_rate(&self.architecture(), config)
        } else {
            config.rate
        }
    }

    pub fn estimate_model(&self) -> Result<ModelEstimate> {
        self.validate()?;
        Ok(self.layout()?.estimate(0))
    }

    fn schema_layout(
        kind: &str,
        samples: &[Sample],
        architecture: &Architecture,
        encoding: Encoding,
    ) -> Result<(data::Schema, Layout)> {
        let schema = data::schema(kind, samples)?;
        ensure!(
            kind == "signal" || schema.labels.len() >= 2,
            "Training requires at least two distinct labels or reply tokens"
        );
        let inputs = if matches!(kind, "signal" | "signal-classifier") {
            schema.inputs.len()
        } else {
            encoding.inputs(kind)?
        };
        let layout = Layout::build(inputs, schema.labels.len(), architecture)?;
        Ok((schema, layout))
    }

    fn initialize(kind: &str, labels: Vec<String>, seed: u64, input: usize) -> Result<Self> {
        let architecture = Architecture::dense_tanh(HIDDEN);
        let layout = Layout::build(input, labels.len(), &architecture)?;
        Self::initialize_layout(kind, labels, vec![], seed, architecture, &layout)
    }

    fn initialize_layout(
        kind: &str,
        labels: Vec<String>,
        input_names: Vec<String>,
        seed: u64,
        architecture: Architecture,
        layout: &Layout,
    ) -> Result<Self> {
        let required = layout
            .params
            .checked_mul(3 * size_of::<f32>())
            .and_then(|bytes| bytes.checked_add(32 * 1024 * 1024))
            .context("Model memory estimate overflow")?;
        if let Some(available) = crate::system::available() {
            ensure!(available >= required as u64, "memory");
        }
        let mut weights = zeros(layout.params)?;
        let mut rng_state = seed;
        for layer in &layout.layers {
            // Preserve the original Xavier initialization and RNG sequence for
            // legacy tanh networks. ReLU families use a fan-in scaled bound.
            let mut bound = match layer.activation {
                Some(Activation::Relu) => (6.0 / layer.input as f32).sqrt(),
                Some(Activation::LeakyRelu) => (6.0 / (1.0001 * layer.input as f32)).sqrt(),
                _ => (6.0 / (layer.input + layer.output) as f32).sqrt(),
            };
            if layer.residual {
                bound /= ((architecture.layers.len() - 1) as f32).sqrt();
            }
            for weight in &mut weights[layer.weights..layer.bias] {
                *weight = uniform_weight(&mut rng_state, bound);
            }
        }
        let (version, width, spec) = if let Some(width) = architecture.legacy_width() {
            (LEGACY_FORMAT_VERSION, width, None)
        } else {
            (FORMAT_VERSION, HIDDEN, Some(architecture))
        };
        Ok(Self {
            labels,
            kind: kind.to_owned(),
            epochs: 0,
            loss: None,
            version,
            weights,
            first_moment: zeros(layout.params)?,
            second_moment: zeros(layout.params)?,
            adam_steps: 0,
            rng_state,
            width,
            input_names,
            architecture: spec,
            feature_encoding: Encoding::Legacy,
            stable_updates: false,
        })
    }

    pub fn architecture(&self) -> Architecture {
        self.architecture
            .clone()
            .unwrap_or_else(|| Architecture::dense_tanh(self.width))
    }

    pub fn width(&self) -> usize {
        self.architecture
            .as_ref()
            .and_then(|spec| spec.layers.first().copied())
            .unwrap_or(self.width)
    }

    pub(crate) fn try_clone_model(&self) -> Result<Self> {
        Ok(Self {
            labels: self.labels.clone(),
            kind: self.kind.clone(),
            epochs: self.epochs,
            loss: self.loss,
            version: self.version,
            weights: copy_values(&self.weights)?,
            first_moment: copy_values(&self.first_moment)?,
            second_moment: copy_values(&self.second_moment)?,
            adam_steps: self.adam_steps,
            rng_state: self.rng_state,
            width: self.width,
            input_names: self.input_names.clone(),
            architecture: self.architecture.clone(),
            feature_encoding: self.feature_encoding,
            stable_updates: self.stable_updates,
        })
    }

    /// Perturb one layer along a deterministic random direction. A goal
    /// search starts a fresh optimizer trajectory if this candidate is kept.
    pub(crate) fn goal_candidate(&self, seed: u64, step: f32) -> Result<Self> {
        ensure!(
            step.is_finite() && (0.00001..=0.5).contains(&step.abs()),
            "Invalid goal step"
        );
        let layout = self.layout()?;
        let mut state = seed;
        let layer = &layout.layers[(random(&mut state) % layout.layers.len() as u64) as usize];
        let mut candidate = self.try_clone_model()?;
        let weight_scale = (layer.input as f32).sqrt().recip();
        let weight_count = layer.bias - layer.weights;
        for (index, weight) in candidate.weights[layer.weights..layer.bias + layer.output]
            .iter_mut()
            .enumerate()
        {
            let scale = if index < weight_count {
                weight_scale
            } else {
                1.0
            };
            let sign = if random(&mut state) & 1 == 0 {
                1.0
            } else {
                -1.0
            };
            *weight =
                (*weight + sign * step * (scale + weight.abs())).clamp(-MAX_WEIGHT, MAX_WEIGHT);
        }
        candidate.first_moment.fill(0.0);
        candidate.second_moment.fill(0.0);
        candidate.adam_steps = 0;
        candidate.validate()?;
        Ok(candidate)
    }

    pub fn is_signal(&self) -> bool {
        matches!(self.kind.as_str(), "signal" | "signal-classifier")
    }

    pub fn is_regression(&self) -> bool {
        self.kind == "signal"
    }

    pub fn is_reply(&self) -> bool {
        self.kind == "reply"
    }

    pub fn input_names(&self) -> &[String] {
        &self.input_names
    }

    fn input_count(&self) -> Result<usize> {
        if self.is_signal() {
            Ok(self.input_names.len())
        } else {
            self.feature_encoding.inputs(&self.kind)
        }
    }

    fn layout(&self) -> Result<Layout> {
        Layout::build(self.input_count()?, self.labels.len(), &self.architecture())
    }

    pub fn validate(&self) -> Result<()> {
        match (self.version, self.architecture.as_ref()) {
            (LEGACY_FORMAT_VERSION, None) => ensure!(
                matches!(self.width, 32 | 64 | 128 | 256),
                "Invalid legacy model hidden width"
            ),
            (FORMAT_VERSION | TRAINING_FORMAT_VERSION, Some(spec)) => {
                ensure!(
                    self.width == HIDDEN,
                    "Architecture model contains a conflicting legacy width"
                );
                spec.validate()?;
            }
            _ => bail!("Unsupported or inconsistent network format version"),
        }
        ensure!(
            if self.version == TRAINING_FORMAT_VERSION {
                self.stable_updates && (!self.is_signal() || self.feature_encoding.is_legacy())
            } else {
                !self.stable_updates && self.feature_encoding.is_legacy()
            },
            "Inconsistent network feature encoding or update policy"
        );
        let input = self.input_count()?;
        if self.is_signal() {
            ensure!(
                (1..=data::MAX_SIGNAL_FIELDS).contains(&input),
                "Invalid signal input count"
            );
            for name in &self.input_names {
                data::validate_field(name)?;
            }
            ensure!(
                self.input_names.windows(2).all(|pair| pair[0] < pair[1]),
                "Signal input fields must be sorted and unique"
            );
        } else {
            ensure!(
                self.input_names.is_empty(),
                "Text model contains signal input fields"
            );
        }
        let (minimum, maximum) = if self.is_regression() {
            (1, data::MAX_SIGNAL_FIELDS)
        } else if self.is_reply() {
            (2, MAX_LABELS)
        } else {
            (2, MAX_CLASS_LABELS)
        };
        ensure!(
            (minimum..=maximum).contains(&self.labels.len()),
            "Model has an invalid output count"
        );
        for label in &self.labels {
            if self.is_signal() {
                data::validate_field(label)?;
            } else {
                validate_label(label)?;
                if self.is_reply() {
                    ensure!(
                        label.trim() == label && label.split_whitespace().count() == 1,
                        "Reply model has an invalid token"
                    );
                }
            }
        }
        if self.is_reply() {
            ensure!(
                self.labels.iter().any(|label| label == data::EOS),
                "Reply model has no end token"
            );
        }
        ensure!(
            self.labels.windows(2).all(|pair| pair[0] < pair[1]),
            "Model labels must be sorted and unique"
        );
        let params = self.layout()?.params;
        ensure!(
            self.weights.len() == params
                && self.first_moment.len() == params
                && self.second_moment.len() == params,
            "Model parameter or optimizer array has an invalid length"
        );
        ensure!(
            self.weights
                .iter()
                .all(|weight| weight.is_finite() && weight.abs() <= MAX_WEIGHT),
            "Model contains an invalid weight or bias"
        );
        ensure!(
            self.first_moment
                .iter()
                .all(|moment| moment.is_finite() && moment.abs() <= MAX_MOMENT),
            "Model contains an invalid Adam first moment"
        );
        ensure!(
            self.second_moment
                .iter()
                .all(|moment| moment.is_finite() && *moment >= 0.0 && *moment <= MAX_MOMENT),
            "Model contains an invalid Adam second moment"
        );
        ensure!(
            self.epochs <= MAX_TOTAL_EPOCHS,
            "Model exceeds the total epoch limit"
        );
        match (self.epochs, self.loss) {
            (0, None) => {}
            (1.., Some(loss)) if loss.is_finite() && loss >= 0.0 => {}
            _ => bail!("Model epoch count and loss are inconsistent"),
        }
        ensure!(
            self.adam_steps <= self.epochs as u64 * MAX_ROWS as u64,
            "Model Adam step count exceeds the supported range"
        );
        if self.adam_steps == 0 {
            ensure!(
                self.first_moment
                    .iter()
                    .chain(&self.second_moment)
                    .all(|moment| *moment == 0.0),
                "Model Adam moments are inconsistent with its step count"
            );
        }
        Ok(())
    }

    pub fn validate_samples(&self, samples: &[Sample]) -> Result<()> {
        self.training_rows(samples).map(drop)
    }

    /// The number of independent training rows, including expanded reply tokens.
    pub fn training_rows(&self, samples: &[Sample]) -> Result<usize> {
        self.validate()?;
        let schema = data::schema(&self.kind, samples)?;
        data::check_schema(self, &schema)?;
        Ok(schema.rows)
    }

    pub fn train_epoch(&mut self, samples: &[Sample], cfg: &Config) -> Result<f32> {
        self.train_epoch_with(samples, cfg, &Trainer::default())
    }
    pub(crate) fn train_epoch_with(
        &mut self,
        samples: &[Sample],
        cfg: &Config,
        trainer: &Trainer,
    ) -> Result<f32> {
        self.train_epoch_with_control(samples, cfg, trainer, &|| false)
    }

    pub(crate) fn train_epoch_with_control(
        &mut self,
        samples: &[Sample],
        cfg: &Config,
        trainer: &Trainer,
        stop: &impl Fn() -> bool,
    ) -> Result<f32> {
        self.train_epoch_with_progress(samples, cfg, trainer, stop, &|_, _, _| {})
    }

    pub(crate) fn train_epoch_with_progress(
        &mut self,
        samples: &[Sample],
        cfg: &Config,
        trainer: &Trainer,
        stop: &impl Fn() -> bool,
        progress: &impl Fn(usize, usize, f32),
    ) -> Result<f32> {
        check_cancel(stop)?;
        self.validate()?;
        let rows = data::prepare(self, samples)?;
        cfg.validate()?;
        ensure!(
            self.epochs < MAX_TOTAL_EPOCHS,
            "Model has reached the total epoch limit"
        );
        check_cancel(stop)?;
        // Commit the epoch only after all calculations and model validation succeed.
        let mut candidate = self.try_clone_model()?;
        let loss = candidate.run_epoch(&rows, cfg, trainer, stop, progress)?;
        check_cancel(stop)?;
        candidate.epochs += 1;
        candidate.loss = Some(loss);
        candidate.validate()?;
        check_cancel(stop)?;
        *self = candidate;
        Ok(loss)
    }

    fn run_epoch(
        &mut self,
        rows: &[data::Row<'_>],
        cfg: &Config,
        trainer: &Trainer,
        stop: &impl Fn() -> bool,
        progress: &impl Fn(usize, usize, f32),
    ) -> Result<f32> {
        #[cfg(not(windows))]
        let _ = trainer;
        let layout = self.layout()?;
        let mut order: Vec<usize> = (0..rows.len()).collect();
        for i in (1..order.len()).rev() {
            let j = (random(&mut self.rng_state) % ((i + 1) as u64)) as usize;
            order.swap(i, j);
        }
        let group_size = cfg.batch * cfg.accumulation;
        let mut gradient = zeros(layout.params)?;
        let mut total_loss = 0.0f64;
        let mut processed = 0usize;
        let progress_stride = cfg.batch.min(16);
        for group in order.chunks(group_size) {
            check_cancel(stop)?;
            gradient.fill(0.0);
            #[cfg(windows)]
            if let Some(gpu) = &trainer.gpu {
                let prior_loss = total_loss;
                let prior_rows = processed;
                let report = |done, loss| {
                    let done = prior_rows + done;
                    progress(done, rows.len(), ((prior_loss + loss) / done as f64) as f32);
                };
                total_loss += self.gpu_group(gpu, rows, group, &mut gradient, stop, &report)?;
                processed += group.len();
                check_cancel(stop)?;
                self.apply_gradient(&gradient, group.len(), cfg)?;
                continue;
            }
            for (offset, &index) in group.iter().enumerate() {
                check_cancel(stop)?;
                let row = &rows[index];
                let input = row.features(self);
                let forward = self.forward(&layout, &input)?;
                let (loss, deltas) = self.loss_deltas(&row.target, &forward);
                ensure!(loss.is_finite(), "Training produced nonfinite loss");
                total_loss += f64::from(loss);
                self.accumulate_logits_gradient(&layout, &input, &forward, &deltas, &mut gradient)?;
                processed += 1;
                if processed.is_multiple_of(progress_stride) || offset + 1 == group.len() {
                    progress(
                        processed,
                        rows.len(),
                        (total_loss / processed as f64) as f32,
                    );
                }
            }
            check_cancel(stop)?;
            self.apply_gradient(&gradient, group.len(), cfg)?;
        }
        Ok((total_loss / rows.len() as f64) as f32)
    }

    #[cfg(windows)]
    fn gpu_group(
        &self,
        gpu: &gpu::Gpu,
        rows: &[data::Row<'_>],
        group: &[usize],
        gradient: &mut [f32],
        stop: &impl Fn() -> bool,
        report: &impl Fn(usize, f64),
    ) -> Result<f64> {
        let mut loss = 0.0;
        let mut processed = 0;
        let limit = gpu.max_rows(self)?;
        ensure!(limit > 0, "gpu_memory");
        for chunk in group.chunks(limit) {
            check_cancel(stop)?;
            let inputs: Vec<_> = chunk.iter().map(|&i| rows[i].features(self)).collect();
            let refs: Vec<_> = inputs.iter().map(Vec::as_slice).collect();
            let pass = gpu.forward(self, &refs)?;
            let mut deltas = Vec::with_capacity(chunk.len());
            for (&index, forward) in chunk.iter().zip(&pass.output) {
                let (row_loss, delta) = self.loss_deltas(&rows[index].target, forward);
                ensure!(row_loss.is_finite(), "Training produced nonfinite loss");
                loss += f64::from(row_loss);
                deltas.push(delta);
            }
            check_cancel(stop)?;
            gpu.backward(pass, &deltas, gradient)?;
            processed += chunk.len();
            report(processed, loss);
        }
        check_cancel(stop)?;
        Ok(loss)
    }

    fn forward(&self, layout: &Layout, input: &[(usize, f32)]) -> Result<Forward> {
        let hidden_count = layout.layers.len() - 1;
        let mut states: Vec<LayerState> = Vec::new();
        states.try_reserve_exact(hidden_count).context("memory")?;
        for layer in &layout.layers[..hidden_count] {
            let mut activated = copy_values(&self.weights[layer.bias..layer.bias + layer.output])?;
            if layer.input_major {
                // Preserve the sparse input-major summation order of legacy models.
                for &(index, value) in input {
                    ensure!(index < layer.input, "Input feature out of range");
                    let start = layer.weights + index * layer.output;
                    for (unit, &weight) in activated
                        .iter_mut()
                        .zip(&self.weights[start..start + layer.output])
                    {
                        *unit += value * weight;
                    }
                }
            } else {
                let previous = states.last().unwrap().values();
                for (unit, value) in activated.iter_mut().enumerate() {
                    let start = layer.weights + unit * layer.input;
                    for (&x, &weight) in previous
                        .iter()
                        .zip(&self.weights[start..start + layer.input])
                    {
                        *value += x * weight;
                    }
                }
            }
            ensure!(
                activated.iter().all(|value| value.is_finite()),
                "Nonfinite hidden projection"
            );
            let activation = layer.activation.unwrap();
            for unit in &mut activated {
                *unit = activation.apply(*unit);
            }
            let residual_output = if layer.residual {
                let mut output = copy_values(&activated)?;
                for (unit, &previous) in output.iter_mut().zip(states.last().unwrap().values()) {
                    *unit += previous;
                }
                ensure!(
                    output.iter().all(|value| value.is_finite()),
                    "Nonfinite residual output"
                );
                Some(output)
            } else {
                None
            };
            states.push(LayerState {
                activated,
                residual_output,
            });
        }
        let output = layout.layers.last().unwrap();
        let hidden = states.last().unwrap().values();
        let mut scores = [0.0; MAX_LABELS];
        for (class, score) in scores[..output.output].iter_mut().enumerate() {
            *score = self.weights[output.bias + class];
            let start = output.weights + class * output.input;
            for (&unit, &weight) in hidden
                .iter()
                .zip(&self.weights[start..start + output.input])
            {
                *score += unit * weight;
            }
        }
        ensure!(
            scores[..output.output]
                .iter()
                .all(|value| value.is_finite()),
            "Nonfinite output projection"
        );
        Ok(self.complete_forward(states, scores))
    }

    fn complete_forward(&self, states: Vec<LayerState>, scores: [f32; MAX_LABELS]) -> Forward {
        let classes = self.labels.len();
        let mut probabilities = [0.0; MAX_LABELS];
        let (max_score, log_sum) = if self.is_regression() {
            for (&score, value) in scores[..classes].iter().zip(&mut probabilities[..classes]) {
                *value = score.tanh();
            }
            (0.0, 0.0)
        } else {
            softmax(&scores[..classes], &mut probabilities[..classes])
        };
        Forward {
            states,
            scores,
            probabilities,
            max_score,
            log_sum,
        }
    }

    fn loss_deltas(&self, target: &data::Target, forward: &Forward) -> (f32, [f32; MAX_LABELS]) {
        match target {
            data::Target::Class(target) => {
                let mut deltas = forward.probabilities;
                deltas[*target] -= 1.0;
                (
                    forward.max_score - forward.scores[*target] + forward.log_sum,
                    deltas,
                )
            }
            data::Target::Values(expected) => {
                let mut deltas = [0.0; MAX_LABELS];
                let scale = 1.0 / expected.len() as f32;
                let mut squared = 0.0;
                for (i, &target) in expected.iter().enumerate() {
                    let output = forward.probabilities[i];
                    let error = output - target;
                    squared += error * error;
                    let derivative = if self.stable_updates {
                        // Evaluate sech²(logit) without subtracting nearly equal
                        // values after the rounded tanh has reached +/-1.
                        let exp = (-2.0 * forward.scores[i].abs()).exp();
                        4.0 * exp / ((1.0 + exp) * (1.0 + exp))
                    } else {
                        1.0 - output * output
                    };
                    deltas[i] = 2.0 * scale * error * derivative;
                }
                (squared * scale, deltas)
            }
        }
    }

    #[cfg(test)]
    fn accumulate_gradient(
        &self,
        layout: &Layout,
        input: &[(usize, f32)],
        target: usize,
        forward: &Forward,
        gradient: &mut [f32],
    ) -> f32 {
        let (loss, deltas) = self.loss_deltas(&data::Target::Class(target), forward);
        self.accumulate_logits_gradient(layout, input, forward, &deltas, gradient)
            .unwrap();
        loss
    }

    fn accumulate_logits_gradient(
        &self,
        layout: &Layout,
        input: &[(usize, f32)],
        forward: &Forward,
        deltas: &[f32],
        gradient: &mut [f32],
    ) -> Result<()> {
        let hidden_count = layout.layers.len() - 1;
        ensure!(
            forward.states.len() == hidden_count,
            "Hidden states required for CPU backpropagation"
        );
        ensure!(
            gradient.len() == layout.params && deltas.len() >= self.labels.len(),
            "Invalid gradient shape"
        );
        let output = layout.layers.last().unwrap();
        let hidden = forward.states.last().unwrap().values();
        let mut upstream = zeros(output.input)?;
        // Output weight and hidden-delta accumulation retains the legacy order.
        for (class, &delta) in deltas[..output.output].iter().enumerate() {
            gradient[output.bias + class] += delta;
            let start = output.weights + class * output.input;
            for (h, hidden_delta) in upstream.iter_mut().enumerate() {
                gradient[start + h] += delta * hidden[h];
                *hidden_delta += delta * self.weights[start + h];
            }
        }
        for index in (0..hidden_count).rev() {
            let layer = &layout.layers[index];
            let state = &forward.states[index];
            let activation = layer.activation.unwrap();
            // The identity branch receives the upstream derivative before
            // multiplying by the activation derivative of the transformed branch.
            let mut prior = if index == 0 {
                Vec::new()
            } else if layer.residual {
                copy_values(&upstream)?
            } else {
                zeros(layer.input)?
            };
            for (h, delta) in upstream.iter_mut().enumerate() {
                *delta *= activation.derivative(state.activated[h]);
                gradient[layer.bias + h] += *delta;
            }
            ensure!(
                upstream.iter().all(|delta| delta.is_finite()),
                "Nonfinite hidden gradient"
            );
            if layer.input_major {
                for &(feature, value) in input {
                    let start = layer.weights + feature * layer.output;
                    for (h, &delta) in upstream.iter().enumerate() {
                        gradient[start + h] += value * delta;
                    }
                }
            } else {
                let previous = forward.states[index - 1].values();
                for (unit, &delta) in upstream.iter().enumerate() {
                    let start = layer.weights + unit * layer.input;
                    for (i, prior_delta) in prior.iter_mut().enumerate() {
                        gradient[start + i] += delta * previous[i];
                        *prior_delta += delta * self.weights[start + i];
                    }
                }
            }
            upstream = prior;
        }
        Ok(())
    }

    fn apply_gradient(&mut self, gradient: &[f32], count: usize, cfg: &Config) -> Result<()> {
        let mut scale = 1.0 / count as f32;
        let rate = self.effective_rate(cfg);
        if self.stable_updates {
            let norm = gradient
                .iter()
                .map(|&g| {
                    let mean = f64::from(g) / count as f64;
                    mean * mean
                })
                .sum::<f64>()
                .sqrt();
            ensure!(norm.is_finite(), "Training produced nonfinite gradient");
            if norm > 5.0 {
                scale *= (5.0 / norm) as f32;
            }
        }
        if cfg.optimizer == "sgd" {
            for (weight, &grad) in self.weights.iter_mut().zip(gradient) {
                *weight -= rate * (grad * scale);
                ensure!(
                    weight.abs() <= MAX_WEIGHT,
                    "Training produced an out-of-range parameter"
                );
            }
            return Ok(());
        }
        self.adam_steps += 1;
        let step = self.adam_steps as f64;
        let correction1 = (1.0 - f64::from(BETA1).powf(step)) as f32;
        let correction2 = (1.0 - f64::from(BETA2).powf(step)) as f32;
        for (i, &grad) in gradient.iter().enumerate() {
            let grad = grad * scale;
            self.first_moment[i] = BETA1 * self.first_moment[i] + (1.0 - BETA1) * grad;
            self.second_moment[i] = BETA2 * self.second_moment[i] + (1.0 - BETA2) * grad * grad;
            let mean = self.first_moment[i] / correction1;
            let variance = self.second_moment[i] / correction2;
            self.weights[i] -= rate * mean / (variance.sqrt() + EPSILON);
            ensure!(
                self.weights[i].abs() <= MAX_WEIGHT,
                "Training produced an out-of-range parameter"
            );
        }
        Ok(())
    }

    /// Evaluate full rows with a single frozen model. Reply rows are expanded
    /// into teacher-forced next-token examples, including EOS.
    pub fn assess(&self, samples: &[Sample], stop: &impl Fn() -> bool) -> Result<Assessment> {
        check_cancel(stop)?;
        self.validate()?;
        let rows = data::prepare(self, samples)?;
        let layout = self.layout()?;
        let mut sum_loss = 0.0f64;
        let mut absolute = 0.0f64;
        let mut squared = 0.0f64;
        let mut correct = 0usize;
        for row in &rows {
            check_cancel(stop)?;
            let input = row.features(self);
            let forward = self.forward(&layout, &input)?;
            let (loss, _) = self.loss_deltas(&row.target, &forward);
            ensure!(loss.is_finite(), "Assessment produced nonfinite loss");
            sum_loss += f64::from(loss);
            match &row.target {
                data::Target::Values(expected) => {
                    for (&actual, &target) in forward.probabilities.iter().zip(expected) {
                        let error = f64::from(actual) - f64::from(target);
                        absolute += error.abs();
                        squared += error * error;
                    }
                }
                data::Target::Class(target) => {
                    let mut predicted = 0;
                    for i in 1..self.labels.len() {
                        if forward.probabilities[i] > forward.probabilities[predicted]
                            || self.is_reply()
                                && forward.probabilities[i] == forward.probabilities[predicted]
                        {
                            predicted = i;
                        }
                    }
                    correct += usize::from(predicted == *target);
                }
            }
        }
        check_cancel(stop)?;
        let count = rows.len() as f64;
        let values = count * self.labels.len() as f64;
        let regression = self.is_regression();
        Ok(Assessment {
            rows: rows.len(),
            loss: if regression {
                (squared / values) as f32
            } else {
                (sum_loss / count) as f32
            },
            accuracy: (!regression).then_some((correct as f64 / count) as f32),
            mae: regression.then_some((absolute / values) as f32),
            rmse: regression.then_some((squared / values).sqrt() as f32),
        })
    }

    /// Canonical fingerprint of this model's actual encoded input.
    pub fn input_fingerprint(&self, text: &str) -> Result<u64> {
        ensure!(
            text.len() <= MAX_TEXT,
            "Input exceeds {MAX_TEXT} UTF-8 bytes"
        );
        if self.is_signal() {
            let signals = data::parse_signals(text)?;
            data::signal_features(&signals, &self.input_names)?;
            return Ok(encoding::signal_fingerprint(&signals));
        }
        let inputs = self.input_count()?;
        let features = if self.is_reply() {
            self.feature_encoding.reply(text, &[], 0)
        } else {
            self.feature_encoding.text(&self.kind, text)
        };
        Ok(encoding::fingerprint(inputs, &features))
    }

    /// Class probabilities, next-token probabilities or normalized real outputs
    /// in the order of the stored labels.
    pub fn predict(&self, text: &str) -> Result<Vec<f32>> {
        self.validate()?;
        ensure!(
            text.len() <= MAX_TEXT,
            "Input exceeds {MAX_TEXT} UTF-8 bytes"
        );
        if self.is_signal() {
            return self.predict_signals(&data::parse_signals(text)?);
        }
        let input = if self.is_reply() {
            self.feature_encoding.reply(text, &[], 0)
        } else {
            self.feature_encoding.text(&self.kind, text)
        };
        let forward = self.forward(&self.layout()?, &input)?;
        Ok(forward.probabilities[..self.labels.len()].to_vec())
    }

    pub fn predict_signals(&self, signals: &BTreeMap<String, f32>) -> Result<Vec<f32>> {
        self.validate()?;
        ensure!(self.is_signal(), "Model does not accept numeric signals");
        let input = data::signal_features(signals, &self.input_names)?;
        let forward = self.forward(&self.layout()?, &input)?;
        Ok(forward.probabilities[..self.labels.len()].to_vec())
    }

    /// Greedy deterministic word generation, bounded by EOS and max_tokens.
    pub fn generate(&self, text: &str, max_tokens: usize) -> Result<String> {
        self.validate()?;
        ensure!(self.is_reply(), "Model is not a reply expert");
        ensure!(
            (1..=data::MAX_REPLY_WORDS).contains(&max_tokens),
            "Reply token limit must be 1 to 64"
        );
        ensure!(
            text.len() <= MAX_TEXT && !text.trim().is_empty(),
            "Invalid reply prompt"
        );
        let layout = self.layout()?;
        let mut words = Vec::new();
        for position in 0..max_tokens {
            let input = self.feature_encoding.reply(text, &words, position);
            let forward = self.forward(&layout, &input)?;
            let index = forward.probabilities[..self.labels.len()]
                .iter()
                .enumerate()
                .max_by(|(_, a), (_, b)| a.total_cmp(b))
                .map(|(i, _)| i)
                .context("Reply vocabulary is empty")?;
            let word = self.labels[index].as_str();
            if word == data::EOS {
                break;
            }
            words.push(word);
        }
        Ok(words.join(" "))
    }

    pub fn params(&self) -> usize {
        self.weights.len()
    }

    pub fn bytes(&self) -> usize {
        self.weights
            .len()
            .saturating_add(self.first_moment.len())
            .saturating_add(self.second_moment.len())
            .saturating_mul(size_of::<f32>())
    }
}

pub(crate) fn parse_signal_json(text: &str) -> Result<BTreeMap<String, f32>> {
    data::parse_signals(text)
}

fn csv_delimiter(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    row: usize,
) -> Result<Option<char>> {
    match chars.next() {
        Some(',') => Ok(Some(',')),
        Some('\n') => Ok(Some('\n')),
        Some('\r') => {
            if chars.peek() == Some(&'\n') {
                chars.next();
            }
            Ok(Some('\n'))
        }
        None => Ok(None),
        _ => bail!("CSV record {row} has text after a closing quote"),
    }
}

fn csv_field(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    row: usize,
    limit: usize,
) -> Result<(String, Option<char>)> {
    let quoted = chars.peek() == Some(&'"');
    let mut field = String::new();
    if quoted {
        chars.next();
    }
    loop {
        let ch = match chars.peek().copied() {
            Some(ch) => ch,
            None if quoted => bail!("CSV record {row} has an unterminated quoted field"),
            None => break,
        };
        if quoted && ch == '"' {
            chars.next();
            if chars.peek() == Some(&'"') {
                chars.next();
                field.push('"');
            } else {
                break;
            }
        } else if !quoted && matches!(ch, ',' | '\r' | '\n') {
            break;
        } else {
            ensure!(
                quoted || ch != '"',
                "CSV record {row} has an unexpected quote"
            );
            field.push(ch);
            chars.next();
        }
        ensure!(
            field.len() <= limit,
            "CSV record {row} contains a field exceeding {limit} UTF-8 bytes"
        );
    }
    Ok((field, csv_delimiter(chars, row)?))
}

fn csv_record(
    chars: &mut std::iter::Peekable<std::str::Chars<'_>>,
    row: usize,
) -> Result<(String, String)> {
    let (text, separator) = csv_field(chars, row, MAX_TEXT)?;
    ensure!(
        separator == Some(','),
        "CSV record {row} must have two fields"
    );
    let (label, end) = csv_field(chars, row, MAX_LABEL)?;
    ensure!(end != Some(','), "CSV record {row} must have two fields");
    Ok((text, label))
}

pub fn parse_csv(text: &str) -> Result<Vec<Sample>> {
    ensure!(text.len() <= MAX_CSV, "CSV exceeds {MAX_CSV} UTF-8 bytes");
    let mut chars = text
        .strip_prefix('\u{feff}')
        .unwrap_or(text)
        .chars()
        .peekable();
    let (text_header, label_header) = csv_record(&mut chars, 1)?;
    ensure!(
        text_header == "text" && label_header == "label",
        "CSV header must be text,label"
    );
    let mut samples = Vec::new();
    let mut bytes = 0;
    let mut labels = BTreeSet::new();
    while chars.peek().is_some() {
        ensure!(
            samples.len() < MAX_ROWS,
            "Dataset exceeds {MAX_ROWS} samples"
        );
        let (text, label) = csv_record(&mut chars, samples.len() + 2)?;
        let sample = Sample { text, label };
        validate_sample(&sample, samples.len() + 1, &mut bytes)?;
        labels.insert(sample.label.clone());
        ensure!(
            labels.len() <= MAX_CLASS_LABELS,
            "Dataset exceeds {MAX_CLASS_LABELS} distinct labels"
        );
        samples.push(sample);
    }
    ensure!(!samples.is_empty(), "Dataset is empty");
    Ok(samples)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dataset() -> Vec<Sample> {
        [
            ("red яблоко", "fruit"),
            ("green яблоко", "fruit"),
            ("sweet apple", "fruit"),
            ("red apple", "fruit"),
            ("blue поезд", "transport"),
            ("fast поезд", "transport"),
            ("blue train", "transport"),
            ("fast train", "transport"),
        ]
        .into_iter()
        .map(|(text, label)| Sample {
            text: text.into(),
            label: label.into(),
        })
        .collect()
    }

    fn config(optimizer: &str) -> Config {
        Config {
            epochs: 20,
            batch: 2,
            rate: 0.01,
            optimizer: optimizer.into(),
            accumulation: 1,
            checkpoint: 0,
        }
    }

    #[test]
    fn parses_quoted_utf8_csv() {
        let samples = parse_csv(
            "\u{feff}text,label\r\n\"one, two\r\n\"\"three\"\"\",\"a,b\"\r\nяблоко,fruit\n",
        )
        .unwrap();
        assert_eq!(samples[0].text, "one, two\r\n\"three\"");
        assert_eq!(samples[0].label, "a,b");
        assert_eq!(samples[1].text, "яблоко");
        for malformed in [
            "text,label",
            "label,text\na,b",
            "text,label\na",
            "text,label\na,b,c",
            "text,label\na,\"b",
            "text,label\na,\"b\"c",
            "text,label\na\"b,c",
            "text,label\n,b",
        ] {
            assert!(parse_csv(malformed).is_err(), "{malformed:?}");
        }
    }

    #[test]
    fn deterministic_unicode_features() {
        for kind in ["word", "char", "hybrid"] {
            let upper = features(kind, "HELLO ПРИВЕТ");
            assert_eq!(upper, features(kind, "hello привет"));
            assert_ne!(upper, features(kind, "apple яблоко"));
            assert!(upper.windows(2).all(|pair| pair[0].0 < pair[1].0));
            let norm: f32 = upper.iter().map(|(_, value)| value * value).sum();
            assert!((norm - 1.0).abs() < 1.0e-6);
        }
        assert!(features("hybrid", "").is_empty());
        assert!(!features("char", "я").is_empty());
    }

    #[test]
    fn softmax_and_loss_are_stable() {
        let mut probabilities = [0.0; 3];
        let (max, log_sum) = softmax(&[1000.0, 1001.0, -1000.0], &mut probabilities);
        let expected = 1.0 / (1.0 + (-1.0f64).exp());
        assert!((f64::from(probabilities[1]) - expected).abs() < 1.0e-7);
        assert!((probabilities.iter().sum::<f32>() - 1.0).abs() < 2.0e-7);
        assert_eq!(probabilities[2], 0.0);
        assert!((f64::from(max - (-1000.0) + log_sum) - (2001.0 - expected.ln())).abs() < 2.0e-4);
    }

    // Independent scalar loss calculation in f64 for a centered finite difference.
    fn reference_loss(weights: &[f64], input: &[(usize, f32)], target: usize) -> f64 {
        let hidden: Vec<f64> = (0..32)
            .map(|h| {
                let sum: f64 = input
                    .iter()
                    .map(|&(i, x)| weights[i * 32 + h] * f64::from(x))
                    .sum();
                (sum + weights[256 * 32 + h]).tanh()
            })
            .collect();
        let scores: Vec<f64> = (0..2)
            .map(|c| {
                let sum: f64 = (0..32)
                    .map(|h| weights[256 * 32 + 32 + c * 32 + h] * hidden[h])
                    .sum();
                sum + weights[256 * 32 + 32 + 64 + c]
            })
            .collect();
        scores.iter().map(|score| score.exp()).sum::<f64>().ln() - scores[target]
    }

    #[test]
    fn gradient_matches_finite_difference() {
        let model = Network::new("word", &dataset(), 11).unwrap();
        let layout = Layout::new(256, 2);
        let input = features("word", "red apple");
        let forward = model.forward(&layout, &input).unwrap();
        let mut gradient = vec![0.0; layout.params];
        let loss = model.accumulate_gradient(&layout, &input, 0, &forward, &mut gradient);
        let mut weights: Vec<f64> = model
            .weights
            .iter()
            .map(|&weight| f64::from(weight))
            .collect();
        assert!((f64::from(loss) - reference_loss(&weights, &input, 0)).abs() < 1.0e-6);
        let step = 1.0e-5;
        for index in [
            input[0].0 * 32 + 3,
            input[0].0 * 32 + 7,
            layout.hidden_bias + 3,
            layout.output_weights + 5,
            layout.output_bias + 1,
        ] {
            weights[index] += step;
            let plus = reference_loss(&weights, &input, 0);
            weights[index] -= 2.0 * step;
            let minus = reference_loss(&weights, &input, 0);
            weights[index] += step;
            let numerical = (plus - minus) / (2.0 * step);
            assert!(
                (f64::from(gradient[index]) - numerical).abs() < 2.0e-6,
                "gradient parameter {index}"
            );
        }
    }

    #[test]
    fn adam_update_matches_scalar_calculation() {
        let mut model = Network::new("word", &dataset(), 2).unwrap();
        let initial_weight = model.weights[0];
        let mut gradient = vec![0.0; model.params()];
        gradient[0] = 4.0;
        let cfg = config("adam");
        model.apply_gradient(&gradient, 2, &cfg).unwrap();
        assert!((model.weights[0] - (initial_weight - cfg.rate)).abs() < 1.0e-7);
        gradient[0] = -2.0;
        model.apply_gradient(&gradient, 2, &cfg).unwrap();
        let b1 = f64::from(BETA1);
        let b2 = f64::from(BETA2);
        let mean = (b1 * (1.0 - b1) * 2.0 - (1.0 - b1)) / (1.0 - b1 * b1);
        let variance = (b2 * (1.0 - b2) * 4.0 + (1.0 - b2)) / (1.0 - b2 * b2);
        let expected = f64::from(initial_weight - cfg.rate)
            - f64::from(cfg.rate) * mean / (variance.sqrt() + f64::from(EPSILON));
        assert!((f64::from(model.weights[0]) - expected).abs() < 1.0e-7);
        assert_eq!(model.adam_steps, 2);
    }

    #[test]
    fn learns_and_resumes_exactly() {
        let samples = dataset();
        for kind in ["word", "char", "hybrid"] {
            let mut original = Network::new(kind, &samples, 123).unwrap();
            let cfg = config("adam");
            let first_loss = original.train_epoch(&samples, &cfg).unwrap();
            for _ in 0..4 {
                original.train_epoch(&samples, &cfg).unwrap();
            }
            let json = serde_json::to_string(&original).unwrap();
            let mut resumed: Network = serde_json::from_str(&json).unwrap();
            resumed.validate().unwrap();
            for _ in 0..14 {
                original.train_epoch(&samples, &cfg).unwrap();
                resumed.train_epoch(&samples, &cfg).unwrap();
            }
            assert_eq!(
                serde_json::to_string(&original).unwrap(),
                serde_json::to_string(&resumed).unwrap()
            );
            assert!(original.loss.unwrap() < first_loss * 0.5);
            for sample in &samples {
                let probabilities = original.predict(&sample.text).unwrap();
                let correct = original.labels.binary_search(&sample.label).unwrap();
                assert!(probabilities[correct] > 0.5);
            }
        }
    }

    #[test]
    fn accumulation_matches_larger_batch_including_remainder() {
        let samples = dataset();
        for optimizer in ["adam", "sgd"] {
            let mut accumulated = Network::new("hybrid", &samples, 7).unwrap();
            let mut direct = accumulated.clone();
            let mut cfg = config(optimizer);
            cfg.batch = 3;
            cfg.accumulation = 2;
            accumulated.train_epoch(&samples, &cfg).unwrap();
            cfg.batch = 6;
            cfg.accumulation = 1;
            direct.train_epoch(&samples, &cfg).unwrap();
            assert_eq!(
                serde_json::to_string(&accumulated).unwrap(),
                serde_json::to_string(&direct).unwrap()
            );
        }
    }

    #[test]
    fn sgd_updates_mean_gradient_and_learns() {
        let samples = dataset();
        let mut model = Network::new("hybrid", &samples, 7).unwrap();
        let mut cfg = config("sgd");
        cfg.rate = 0.1;
        let initial_weight = model.weights[0];
        let mut gradient = vec![0.0; model.params()];
        gradient[0] = 4.0;
        model.apply_gradient(&gradient, 2, &cfg).unwrap();
        assert!((model.weights[0] - (initial_weight - 0.2)).abs() < 1.0e-7);
        assert_eq!(model.adam_steps, 0);
        assert!(
            model
                .first_moment
                .iter()
                .chain(&model.second_moment)
                .all(|value| *value == 0.0)
        );
        let first = model.train_epoch(&samples, &cfg).unwrap();
        for _ in 0..29 {
            model.train_epoch(&samples, &cfg).unwrap();
        }
        assert!(model.loss.unwrap() < first);
    }

    #[test]
    fn failed_epoch_keeps_last_valid_model() {
        let samples = dataset();
        let mut model = Network::new("word", &samples, 7).unwrap();
        model.epochs = 1;
        model.loss = Some(1.0);
        model.adam_steps = 1;
        model.first_moment[0] = MAX_MOMENT;
        model.validate().unwrap();
        let before = serde_json::to_string(&model).unwrap();
        assert!(model.train_epoch(&samples, &config("adam")).is_err());
        assert_eq!(before, serde_json::to_string(&model).unwrap());
    }

    #[test]
    fn invalid_inputs_and_models_are_rejected() {
        let samples = dataset();
        let model = Network::new("word", &samples, 7).unwrap();
        assert_eq!(model.params(), 8290);
        assert_eq!(model.bytes(), 8290 * 12);
        let mut malformed = model.clone();
        malformed.weights.pop();
        assert!(malformed.predict("hello").is_err());
        malformed = model.clone();
        malformed.first_moment.push(0.0);
        assert!(malformed.validate().is_err());
        malformed = model.clone();
        malformed.weights.resize(100_000, 0.0);
        let serialized = serde_json::to_string(&malformed).unwrap();
        let untrusted: Network = serde_json::from_str(&serialized).unwrap();
        assert!(untrusted.predict("text").is_err());
        malformed = model.clone();
        malformed.weights[0] = f32::NAN;
        assert!(malformed.validate().is_err());
        malformed = model.clone();
        malformed.second_moment[0] = -1.0;
        assert!(malformed.validate().is_err());
        malformed = model.clone();
        malformed.labels.reverse();
        assert!(malformed.validate().is_err());
        malformed = model.clone();
        malformed.labels = (0..65).map(|i| format!("{i:02}")).collect();
        assert!(malformed.validate().is_err());
        malformed = model.clone();
        malformed.kind = "unknown".into();
        assert!(malformed.validate().is_err());
        malformed = model.clone();
        malformed.epochs = usize::MAX;
        assert!(malformed.validate().is_err());
        let unknown_sample = [Sample {
            text: "hello".into(),
            label: "unknown".into(),
        }];
        assert!(model.validate_samples(&unknown_sample).is_err());
        assert!(model.predict(&"a".repeat(MAX_TEXT + 1)).is_err());
        let mut cfg = config("adam");
        cfg.rate = f32::INFINITY;
        assert!(cfg.validate().is_err());
        cfg.rate = 0.1;
        cfg.accumulation = usize::MAX;
        assert!(cfg.validate().is_err());
    }
}
