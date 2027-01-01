// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

use crate::{
    graph::Graph,
    network::{Config, Network, Sample, parameter_storage_bound},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufReader, BufWriter, Read, Write},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

mod demos;
mod learning;
pub use demos::example_data;
pub(crate) use demos::plan as demo_plan;
pub use learning::{EpochQuality, Exposure, LearningState, MAX_EXPOSURE_KEYS, MAX_QUALITY_HISTORY};

const MIB: usize = 1024 * 1024;
// Larger experts use packed parameter arrays. The limits bound parsing and
// disk use independently of a particular machine's RAM/VRAM admission check.
pub const FILE_LIMIT: usize = 2048 * MIB;
pub const MODEL_FILE_LIMIT: usize = 640 * MIB;
pub(crate) const PROJECT_DATA_LIMIT: usize = 20 * MIB;
pub const EXPERT_LIMIT: usize = 24;
pub const DATA: &str = include_str!("../assets/helpdesk.csv");

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Expert {
    pub id: u32,
    pub name: String,
    pub model: Network,
    pub data: Vec<Sample>,
    pub config: Config,
    pub remaining: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub learning: Option<LearningState>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Variant {
    pub name: String,
    pub graph: Graph,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Mixture {
    pub experts: Vec<u32>,
    pub gate: Network,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Project {
    pub format: u32,
    pub name: String,
    pub experts: Vec<Expert>,
    pub graph: Graph,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub variants: Vec<Variant>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mixture: Option<Mixture>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub demo_scenario: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub example_input: Option<String>,
}

pub fn name_ok(name: &str) -> Result<()> {
    ensure!(
        !name.trim().is_empty()
            && name.chars().count() <= 64
            && !name.chars().any(|c| c.is_control()),
        "name"
    );
    Ok(())
}

pub fn check_memory(available: Option<u64>, needed: usize) -> Result<()> {
    if let Some(free) = available {
        ensure!(free > needed.saturating_add(32 * MIB) as u64, "memory");
    }
    Ok(())
}

pub fn read_limited(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let f = File::open(path).context("open")?;
    let size = f.metadata()?.len();
    ensure!(size <= limit as u64, "size");
    check_memory(
        crate::system::available(),
        (size as usize).saturating_mul(6),
    )?;
    let mut buf = Vec::new();
    buf.try_reserve_exact(size as usize).context("memory")?;
    f.take(limit as u64 + 1).read_to_end(&mut buf)?;
    ensure!(buf.len() <= limit, "size");
    Ok(buf)
}

pub fn read_json<T: DeserializeOwned>(path: &Path, limit: usize) -> Result<T> {
    let file = File::open(path).context("open")?;
    let size = file.metadata()?.len();
    ensure!(size <= limit as u64, "size");
    check_memory(
        crate::system::available(),
        (size as usize).saturating_mul(6),
    )?;
    // Stream from disk rather than holding a second full project in memory.
    let mut reader = BufReader::new(file.take(limit as u64 + 1));
    let value = serde_json::from_reader(&mut reader).context("corrupt")?;
    ensure!(reader.into_inner().limit() > 0, "size");
    Ok(value)
}

pub fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    write_json_limited(path, value, FILE_LIMIT)
}

struct LimitedWriter<W> {
    inner: W,
    remaining: usize,
    exceeded: bool,
}

impl<W: Write> Write for LimitedWriter<W> {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        if data.len() > self.remaining {
            self.exceeded = true;
            return Err(io::Error::other("size"));
        }
        let written = self.inner.write(data)?;
        self.remaining -= written;
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.inner.flush()
    }
}

pub(crate) fn write_json_limited(path: &Path, value: &impl Serialize, limit: usize) -> Result<()> {
    write_atomic(path, |file| {
        let mut writer = LimitedWriter {
            inner: BufWriter::new(file),
            remaining: limit,
            exceeded: false,
        };
        let result = serde_json::to_writer(&mut writer, value);
        ensure!(!writer.exceeded, "size");
        result.context("write")?;
        writer.flush().context("write")
    })
}

/// Same-directory temporary file, explicit flush, then replace. A failed
/// serialization, flush or rename leaves the last readable version in place.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
    write_atomic(path, |file| file.write_all(bytes).context("write"))
}

fn write_atomic(path: &Path, write: impl FnOnce(&mut File) -> Result<()>) -> Result<()> {
    static COUNTER: AtomicU64 = AtomicU64::new(0);
    let temp = path.with_file_name(format!(
        ".hren-{}-{}-{}.tmp",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)?
            .as_nanos(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    ));
    let mut file = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&temp)
        .context("write")?;
    let result = write(&mut file).and_then(|_| file.sync_all().context("write"));
    drop(file);
    if let Err(e) = result.and_then(|_| fs::rename(&temp, path).context("write")) {
        let _ = fs::remove_file(temp);
        return Err(e);
    }
    Ok(())
}

pub(crate) fn expert_storage_bound(params: usize) -> usize {
    parameter_storage_bound(params).saturating_add(65536)
}

pub(crate) fn dataset_storage_bound(data: &[Sample]) -> Result<usize> {
    data.iter().try_fold(0usize, |total, sample| {
        Ok(total.saturating_add(serde_json::to_vec(sample)?.len() + 1))
    })
}

impl Expert {
    pub fn check(&self) -> Result<()> {
        name_ok(&self.name)?;
        ensure!(
            self.id > 0 && self.config.epochs >= self.remaining,
            "corrupt"
        );
        self.config.validate().context("config")?;
        self.model.validate().context("model")?;
        ensure!(
            self.model.epochs.saturating_add(self.remaining) <= crate::network::MAX_TOTAL_EPOCHS,
            "config"
        );
        if !self.data.is_empty() {
            self.model.validate_samples(&self.data).context("dataset")?;
        }
        ensure!(self.remaining == 0 || !self.data.is_empty(), "corrupt");
        if let Some(state) = &self.learning {
            state.check(self)?;
        }
        Ok(())
    }
    pub fn summary(&self) -> Value {
        let mut summary = json!({"id":self.id,"name":self.name,"kind":self.model.kind,"params":self.model.params(),
            "bytes":self.model.bytes(),"epochs":self.model.epochs,"loss":self.model.loss,"labels":self.model.labels,
            "width":self.model.width(),"architecture":self.model.architecture(),"inputs":self.model.input_names(),
            "samples":self.data.len(),"config":self.config,"remaining":self.remaining});
        if let Some(state) = &self.learning {
            summary["learning"] = state.summary();
        }
        summary
    }
}

impl Project {
    pub fn new(name: &str) -> Result<Self> {
        name_ok(name)?;
        Ok(Self {
            format: 1,
            name: name.trim().into(),
            experts: vec![],
            graph: Graph::default(),
            variants: vec![],
            mixture: None,
            demo_scenario: None,
            example_input: None,
        })
    }
    pub fn demo() -> Result<Self> {
        Self::demo_with(&crate::network::Trainer::default())
    }
    pub(crate) fn demo_with(trainer: &crate::network::Trainer) -> Result<Self> {
        let mut p = demo_plan("helpdesk", false)?;
        for e in &mut p.experts {
            while e.remaining > 0 {
                e.model.train_epoch_with(&e.data, &e.config, trainer)?;
                e.record_current_training()?;
                e.remaining -= 1;
            }
        }
        p.validate()?;
        p.graph.validate(&p.experts)?;
        Ok(p)
    }
    pub fn by_id(&self, id: u32) -> Result<&Expert> {
        self.experts
            .iter()
            .find(|e| e.id == id)
            .context("missing_expert")
    }
    pub fn next_id(&self) -> Result<u32> {
        ensure!(self.experts.len() < EXPERT_LIMIT, "limit");
        self.experts
            .iter()
            .map(|e| e.id)
            .max()
            .unwrap_or(0)
            .checked_add(1)
            .context("limit")
    }
    pub fn validate(&self) -> Result<()> {
        ensure!(self.format == 1, "version");
        name_ok(&self.name)?;
        ensure!(self.experts.len() <= EXPERT_LIMIT, "limit");
        let mut ids = std::collections::BTreeSet::new();
        let mut names = std::collections::BTreeSet::new();
        for e in &self.experts {
            ensure!(ids.insert(e.id), "corrupt");
            ensure!(names.insert(e.name.trim().to_lowercase()), "duplicate_name");
            e.check()?;
        }
        ensure!(self.variants.len() <= 6, "variant_limit");
        let mut used = std::collections::BTreeSet::new();
        for variant in &self.variants {
            name_ok(&variant.name)?;
            ensure!(
                variant.name == variant.name.trim() && used.insert(&variant.name),
                "name"
            );
            variant
                .graph
                .validate_with(&self.experts, self.mixture.as_ref())?;
        }
        if let Some(m) = &self.mixture {
            m.gate.validate().context("mixture_missing")?;
            ensure!(
                (2..=8).contains(&m.experts.len())
                    && m.experts.windows(2).all(|w| w[0] < w[1])
                    && m.gate.epochs > 0
                    && m.gate.kind == "hybrid"
                    && m.gate.labels
                        == (1..=m.experts.len())
                            .map(|i| format!("expert-{i}"))
                            .collect::<Vec<_>>(),
                "mixture_missing"
            );
            let labels = &self.by_id(m.experts[0])?.model.labels;
            for &id in &m.experts {
                let e = self.by_id(id)?;
                ensure!(
                    e.model.epochs > 0
                        && !e.model.is_signal()
                        && !e.model.is_reply()
                        && e.model.labels == *labels,
                    "incompatible"
                );
            }
        }
        let (storage, data_storage) = self.storage_bound()?;
        ensure!(
            storage <= FILE_LIMIT && data_storage <= PROJECT_DATA_LIMIT,
            "size"
        );
        ensure!(
            self.demo_scenario
                .as_deref()
                .is_none_or(|s| matches!(s, "network" | "text-flow"))
                && self
                    .example_input
                    .as_ref()
                    .is_none_or(|s| !s.trim().is_empty() && s.len() <= 16384),
            "corrupt"
        );
        self.graph.check_draft(&self.experts)
    }
    pub fn evaluation_example(&self) -> Option<(&'static str, &'static str)> {
        match self.demo_scenario.as_deref() {
            Some("network") => Some(("signal", demos::NETWORK_TEST)),
            Some("text-flow") => Some(("reply", demos::TEXT_TEST)),
            _ => None,
        }
    }
    /// Resident allocation estimate for candidate copies, excluding OS/renderer.
    /// Conservative on-disk bound used before allocating a proposed expert.
    /// Large arrays use packed f32 encodings; small legacy arrays retain their
    /// original JSON representation, including full-precision Adam moments.
    pub(crate) fn storage_bound(&self) -> Result<(usize, usize)> {
        let mut models = MIB;
        let mut data = 0usize;
        for expert in &self.experts {
            models = models.saturating_add(expert_storage_bound(expert.model.params()));
            data = data.saturating_add(dataset_storage_bound(&expert.data)?);
            if let Some(learning) = &expert.learning {
                let (metadata, validation_data) = learning.storage_bound()?;
                models = models.saturating_add(metadata);
                data = data.saturating_add(validation_data);
            }
        }
        if let Some(mixture) = &self.mixture {
            models = models.saturating_add(expert_storage_bound(mixture.gate.params()));
        }
        Ok((models.saturating_add(data), data))
    }

    pub fn working_bytes(&self) -> usize {
        let models = self
            .experts
            .iter()
            .map(|e| {
                e.model.bytes()
                    + e.data
                        .iter()
                        .map(|row| row.text.len() + row.label.len() + std::mem::size_of::<Sample>())
                        .sum::<usize>()
                    + e.learning.as_ref().map_or(0, LearningState::working_bytes)
            })
            .sum::<usize>();
        models + self.mixture.as_ref().map_or(0, |m| m.gate.bytes()) + MIB
    }
    pub fn summary(&self) -> Value {
        let mixture=self.mixture.as_ref().map(|m| json!({"experts":m.experts,"params":m.gate.params(),"loss":m.gate.loss,"bytes":m.gate.bytes()}));
        let mut value = json!({"name":self.name,"experts":self.experts.iter().map(Expert::summary).collect::<Vec<_>>(),"graph":self.graph,"variants":self.variants,"mixture":mixture});
        if let Some(scenario) = &self.demo_scenario {
            value["demoScenario"] = json!(scenario);
        }
        if let Some(input) = &self.example_input {
            value["exampleInput"] = json!(input);
        }
        value
    }
    pub fn load(path: &Path) -> Result<Self> {
        let p: Self = read_json(path, FILE_LIMIT)?;
        p.validate()?;
        Ok(p)
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        // The streaming writer encodes at most one parameter array at a time.
        check_memory(
            crate::system::available(),
            self.working_bytes()
                .saturating_mul(2)
                .saturating_add(16 * MIB),
        )?;
        write_json(path, self)
    }
}

#[cfg(test)]
mod storage_tests {
    use super::*;

    #[test]
    fn bounded_streaming_write_leaves_previous_file_intact() -> Result<()> {
        let path = std::env::temp_dir().join(format!(
            "hren-storage-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)?
                .as_nanos()
        ));
        let result = (|| {
            write_json_limited(&path, &json!({"value":42}), 32)?;
            let before = fs::read(&path)?;
            let result =
                write_json_limited(&path, &json!({"value":"too long to fit".repeat(10)}), 32);
            ensure!(
                result.unwrap_err().to_string() == "size",
                "limit check failed"
            );
            assert_eq!(fs::read(&path)?, before);
            assert_eq!(
                read_json::<Value>(&path, before.len())?,
                json!({"value":42})
            );
            assert!(read_json::<Value>(&path, before.len() - 1).is_err());
            Ok(())
        })();
        if path.is_file() {
            fs::remove_file(path)?;
        }
        result
    }
}
