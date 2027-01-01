// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Local provenance and measured quality for an expert's successive fits.
use super::{Expert, dataset_storage_bound};
use crate::network::{Assessment, MAX_TOTAL_EPOCHS, Sample};
use anyhow::{Result, ensure};
use serde::{
    Deserialize, Deserializer, Serialize,
    de::{Error, SeqAccess, Visitor},
};
use serde_json::{Value, json};
use std::{borrow::Cow, fmt, marker::PhantomData, mem::size_of};

pub const MAX_EXPOSURE_KEYS: usize = 100_000;
pub const MAX_QUALITY_HISTORY: usize = 512;
const MAX_VALIDATION_ROWS: usize = 20_000;

// Bound parsing allocations before validating the loaded project.
fn bounded<'de, D, T, const LIMIT: usize>(deserializer: D) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Bounded<T, const LIMIT: usize>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>, const LIMIT: usize> Visitor<'de> for Bounded<T, LIMIT> {
        type Value = Vec<T>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(formatter, "an array with at most {LIMIT} entries")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Self::Value, A::Error> {
            if sequence.size_hint().is_some_and(|size| size > LIMIT) {
                return Err(A::Error::custom("Learning-state array too large"));
            }
            let mut values = Vec::new();
            while let Some(value) = sequence.next_element()? {
                if values.len() == LIMIT {
                    return Err(A::Error::custom("Learning-state array too large"));
                }
                values.try_reserve(1).map_err(A::Error::custom)?;
                values.push(value);
            }
            Ok(values)
        }
    }
    deserializer.deserialize_seq(Bounded::<T, LIMIT>(PhantomData))
}

fn exposure_keys<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u64>, D::Error> {
    bounded::<D, u64, MAX_EXPOSURE_KEYS>(d)
}

fn validation_rows<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<Sample>, D::Error> {
    bounded::<D, Sample, MAX_VALIDATION_ROWS>(d)
}

fn quality_history<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<EpochQuality>, D::Error> {
    bounded::<D, EpochQuality, MAX_QUALITY_HISTORY>(d)
}

/// Input feature identities are stored separately for optimization and model
/// selection. Completeness can only be lost, including when the bound is met.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Exposure {
    pub complete: bool,
    #[serde(deserialize_with = "exposure_keys")]
    pub training: Vec<u64>,
    #[serde(deserialize_with = "exposure_keys")]
    pub validation: Vec<u64>,
}

impl Exposure {
    fn new(complete: bool) -> Self {
        Self {
            complete,
            training: vec![],
            validation: vec![],
        }
    }

    pub fn contains(&self, key: u64) -> bool {
        self.was_trained(key) || self.was_validated(key)
    }

    pub fn was_trained(&self, key: u64) -> bool {
        self.training.binary_search(&key).is_ok()
    }

    pub fn was_validated(&self, key: u64) -> bool {
        self.validation.binary_search(&key).is_ok()
    }

    fn record(&mut self, mut keys: Vec<u64>, validation: bool) {
        let left = MAX_EXPOSURE_KEYS.saturating_sub(self.len());
        let destination = if validation {
            &mut self.validation
        } else {
            &mut self.training
        };
        keys.sort_unstable();
        keys.dedup();
        keys.retain(|key| destination.binary_search(key).is_err());
        if keys.len() > left {
            self.complete = false;
            keys.truncate(left);
        }
        destination.extend(keys);
        destination.sort_unstable();
    }

    fn len(&self) -> usize {
        self.training.len().saturating_add(self.validation.len())
    }

    fn check(&self) -> Result<()> {
        ensure!(self.len() <= MAX_EXPOSURE_KEYS, "corrupt");
        for keys in [&self.training, &self.validation] {
            ensure!(keys.windows(2).all(|pair| pair[0] < pair[1]), "corrupt");
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EpochQuality {
    pub epoch: usize,
    pub train: Option<Assessment>,
    pub validation: Option<Assessment>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LearningState {
    pub exposure: Exposure,
    pub source: String,
    pub seed: u64,
    #[serde(deserialize_with = "validation_rows")]
    pub validation: Vec<Sample>,
    #[serde(deserialize_with = "quality_history")]
    pub history: Vec<EpochQuality>,
}

impl LearningState {
    pub fn new(source: impl Into<String>, seed: u64, complete: bool) -> Self {
        Self {
            exposure: Exposure::new(complete),
            source: source.into(),
            seed,
            validation: vec![],
            history: vec![],
        }
    }

    /// Keep a bounded, ordered history. An epoch repeated after restoration
    /// replaces the abandoned part of the old trajectory.
    pub fn push_quality(&mut self, quality: EpochQuality) {
        self.history.retain(|entry| entry.epoch < quality.epoch);
        self.history.push(quality);
        if self.history.len() > MAX_QUALITY_HISTORY {
            self.history
                .drain(..self.history.len() - MAX_QUALITY_HISTORY);
        }
    }

    pub(super) fn check(&self, expert: &Expert) -> Result<()> {
        self.exposure.check()?;
        ensure!(
            !self.source.is_empty()
                && self.source.len() <= 32
                && self
                    .source
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_')),
            "corrupt"
        );
        ensure!(
            self.validation.len() <= MAX_VALIDATION_ROWS
                && self.history.len() <= MAX_QUALITY_HISTORY,
            "corrupt"
        );
        if !self.validation.is_empty() {
            expert.model.validate_samples(&self.validation)?;
        }
        ensure!(
            self.history
                .windows(2)
                .all(|pair| pair[0].epoch < pair[1].epoch),
            "corrupt"
        );
        for entry in &self.history {
            ensure!(
                (1..=MAX_TOTAL_EPOCHS).contains(&entry.epoch)
                    && (entry.train.is_some() || entry.validation.is_some()),
                "corrupt"
            );
            for assessment in [&entry.train, &entry.validation].into_iter().flatten() {
                ensure!(
                    (1..=MAX_VALIDATION_ROWS).contains(&assessment.rows)
                        && assessment.loss.is_finite()
                        && assessment.loss >= 0.0
                        && assessment
                            .accuracy
                            .is_none_or(|value| (0.0..=1.0).contains(&value))
                        && [assessment.mae, assessment.rmse]
                            .into_iter()
                            .flatten()
                            .all(|value| (0.0..=2.0).contains(&value)),
                    "corrupt"
                );
            }
        }
        ensure!(
            !self.exposure.complete
                || expert.model.epochs == 0
                || !self.exposure.training.is_empty(),
            "corrupt"
        );
        Ok(())
    }

    pub(super) fn storage_bound(&self) -> Result<(usize, usize)> {
        let data = dataset_storage_bound(&self.validation)?;
        // A decimal u64 plus separator fits in 21 bytes. Measurements are
        // bounded scalar JSON objects, independent of the model parameter size.
        let metadata = 512usize
            .saturating_add(self.source.len() * 6)
            .saturating_add(self.exposure.len().saturating_mul(22))
            .saturating_add(self.history.len().saturating_mul(512));
        Ok((metadata, data))
    }

    pub(super) fn working_bytes(&self) -> usize {
        size_of::<Self>()
            + self.source.len()
            + self.exposure.len() * size_of::<u64>()
            + self.history.len() * size_of::<EpochQuality>()
            + self
                .validation
                .iter()
                .map(|row| row.text.len() + row.label.len() + size_of::<Sample>())
                .sum::<usize>()
    }

    pub(super) fn summary(&self) -> Value {
        json!({"source":self.source,"seed":self.seed,"validationSamples":self.validation.len(),
            "exposureComplete":self.exposure.complete,"history":self.history})
    }
}

impl Expert {
    fn fingerprints(&self, data: &[Sample]) -> Result<Vec<u64>> {
        data.iter()
            .map(|row| self.model.input_fingerprint(&row.text))
            .collect()
    }

    pub fn ensure_learning(&mut self) -> Result<&mut LearningState> {
        if self.learning.is_none() {
            let mut state = LearningState::new("legacy", 0, self.model.epochs == 0);
            if self.model.epochs > 0 {
                state.exposure.record(self.fingerprints(&self.data)?, false);
            }
            self.learning = Some(state);
        }
        Ok(self.learning.as_mut().unwrap())
    }

    pub fn record_current_training(&mut self) -> Result<()> {
        let keys = self.fingerprints(&self.data)?;
        self.ensure_learning()?.exposure.record(keys, false);
        Ok(())
    }

    pub fn record_training(&mut self, data: &[Sample]) -> Result<()> {
        let keys = self.fingerprints(data)?;
        self.ensure_learning()?.exposure.record(keys, false);
        Ok(())
    }

    pub fn record_current_validation(&mut self) -> Result<()> {
        let keys = self
            .learning
            .as_ref()
            .map_or_else(|| Ok(vec![]), |state| self.fingerprints(&state.validation))?;
        self.ensure_learning()?.exposure.record(keys, true);
        Ok(())
    }

    pub fn exposure_complete(&self) -> bool {
        self.learning
            .as_ref()
            .is_some_and(|state| state.exposure.complete)
    }

    /// Legacy attached rows provide evidence of some exposure, never a
    /// guarantee of complete training history. Build that fallback once per
    /// evaluation rather than rescanning the dataset for every test row.
    pub fn known_exposure(&self) -> Result<Cow<'_, Exposure>> {
        if let Some(state) = &self.learning {
            Ok(Cow::Borrowed(&state.exposure))
        } else {
            let mut exposure = Exposure::new(false);
            if self.model.epochs > 0 {
                exposure.record(self.fingerprints(&self.data)?, false);
            }
            Ok(Cow::Owned(exposure))
        }
    }

    pub fn test_overlap(&self, text: &str) -> Result<bool> {
        Ok(self
            .known_exposure()?
            .contains(self.model.input_fingerprint(text)?))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::{Config, Network, parse_training_csv};

    fn expert(learning: Option<LearningState>) -> Result<Expert> {
        let data = parse_training_csv("in:x,label\n-0.8,low\n0.8,high", "signal-classifier")?;
        let model = Network::new("signal-classifier", &data, 42)?;
        Ok(Expert {
            id: 1,
            name: "Signals".into(),
            model,
            data,
            config: Config {
                epochs: 1,
                batch: 2,
                rate: 0.01,
                optimizer: "adam".into(),
                accumulation: 1,
                checkpoint: 0,
            },
            remaining: 0,
            learning,
        })
    }

    #[test]
    fn legacy_representation_is_unchanged_and_unknown_remains_sticky() -> Result<()> {
        let mut expert = expert(None)?;
        expert.model.train_epoch(&expert.data, &expert.config)?;
        let before = serde_json::to_vec(&expert)?;
        let mut restored: Expert = serde_json::from_slice(&before)?;
        assert_eq!(serde_json::to_vec(&restored)?, before);
        assert!(
            !serde_json::to_value(&restored)?
                .as_object()
                .unwrap()
                .contains_key("learning")
        );
        assert!(!restored.exposure_complete());
        assert!(restored.test_overlap(r#"{"x":-0.8}"#)?);
        restored.ensure_learning()?;
        restored.data = parse_training_csv("in:x,label\n-0.2,low\n0.2,high", "signal-classifier")?;
        restored
            .model
            .train_epoch(&restored.data, &restored.config)?;
        restored.record_current_training()?;
        assert!(!restored.exposure_complete());
        assert!(restored.test_overlap(r#"{"x":-0.8}"#)?);
        assert!(restored.test_overlap(r#"{"x":-0.2}"#)?);
        restored.check()?;
        Ok(())
    }

    #[test]
    fn exposure_is_bounded_sorted_and_validation_survives_replacement() -> Result<()> {
        let mut e = expert(Some(LearningState::new("csv", 42, true)))?;
        e.model.train_epoch(&e.data, &e.config)?;
        e.record_current_training()?;
        e.learning.as_mut().unwrap().validation =
            parse_training_csv("in:x,label\n-0.3,low\n0.3,high", "signal-classifier")?;
        e.record_current_validation()?;
        let key = e.model.input_fingerprint(r#"{"x":0.3}"#)?;
        e.learning.as_mut().unwrap().validation.clear();
        assert!(e.learning.as_ref().unwrap().exposure.was_validated(key));
        assert!(e.test_overlap(r#"{"x":0.3}"#)?);
        assert!(e.exposure_complete());
        let encoded = serde_json::to_vec(&e)?;
        let restored: Expert = serde_json::from_slice(&encoded)?;
        restored.check()?;
        assert!(restored.test_overlap(r#"{"x":0.3}"#)?);
        assert!(restored.summary()["learning"].get("exposure").is_none());
        let mut exposure = Exposure::new(true);
        exposure.record((0..MAX_EXPOSURE_KEYS as u64).rev().collect(), false);
        assert!(exposure.complete);
        exposure.record(vec![0, MAX_EXPOSURE_KEYS as u64], false);
        assert!(!exposure.complete);
        assert_eq!(exposure.len(), MAX_EXPOSURE_KEYS);
        assert!(exposure.contains(0));
        exposure.record(vec![0], false);
        assert!(!exposure.complete);
        exposure.check()?;
        Ok(())
    }
}
