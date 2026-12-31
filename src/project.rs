// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

use crate::{
    graph::Graph,
    network::{Config, Network, Sample, parse_csv},
};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
};

const MIB: usize = 1024 * 1024;
pub const FILE_LIMIT: usize = 64 * MIB;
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
    let bytes = read_limited(path, limit)?;
    serde_json::from_slice(&bytes).context("corrupt")
}

pub fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    let bytes = serde_json::to_vec(value)?;
    ensure!(bytes.len() <= FILE_LIMIT, "size");
    atomic_write(path, &bytes).context("write")
}

/// Same-directory temporary file, explicit flush, then replace. A failed
/// serialization, flush or rename leaves the last readable version in place.
pub fn atomic_write(path: &Path, bytes: &[u8]) -> Result<()> {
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
        .open(&temp)?;
    let result = file.write_all(bytes).and_then(|_| file.sync_all());
    drop(file);
    if let Err(e) = result.and_then(|_| fs::rename(&temp, path)) {
        let _ = fs::remove_file(temp);
        return Err(e.into());
    }
    Ok(())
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
        Ok(())
    }
    pub fn summary(&self) -> Value {
        json!({"id":self.id,"name":self.name,"kind":self.model.kind,"params":self.model.params(),
            "bytes":self.model.bytes(),"epochs":self.model.epochs,"loss":self.model.loss,"labels":self.model.labels,
            "samples":self.data.len(),"config":self.config,"remaining":self.remaining})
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
        })
    }
    pub fn demo() -> Result<Self> {
        Self::demo_with(&crate::network::Trainer::default())
    }
    pub(crate) fn demo_with(trainer: &crate::network::Trainer) -> Result<Self> {
        let mut p = Self::new("Help desk")?;
        for (i, (kind, name)) in [
            ("word", "Keywords"),
            ("char", "Spelling"),
            ("hybrid", "Phrases"),
        ]
        .iter()
        .enumerate()
        {
            let data = parse_csv(DATA)?;
            let mut model = Network::new(kind, &data, 42 + i as u64)?;
            let config = Config {
                epochs: 12,
                rate: 0.01,
                batch: 16,
                optimizer: "adam".into(),
                accumulation: 1,
                checkpoint: 0,
            };
            for _ in 0..config.epochs {
                model.train_epoch_with(&data, &config, trainer)?;
            }
            p.experts.push(Expert {
                id: i as u32 + 1,
                name: name.to_string(),
                model,
                data,
                config,
                remaining: 0,
            });
        }
        p.graph = Graph::parallel(&[1, 2, 3]);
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
        let mut size = 0usize;
        for e in &self.experts {
            ensure!(ids.insert(e.id), "corrupt");
            ensure!(names.insert(e.name.trim().to_lowercase()), "duplicate_name");
            e.check()?;
            // Count JSON escapes before training. Leave room for all model arrays,
            // including Adam buffers which can grow from zeros to full decimals.
            for sample in &e.data {
                size += serde_json::to_vec(sample)?.len() + 1;
                ensure!(size <= 20 * MIB, "size");
            }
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
                    e.model.epochs > 0 && e.model.labels == *labels,
                    "incompatible"
                );
            }
        }
        self.graph.check_draft(&self.experts)
    }
    pub fn summary(&self) -> Value {
        let mixture=self.mixture.as_ref().map(|m| json!({"experts":m.experts,"params":m.gate.params(),"loss":m.gate.loss,"bytes":m.gate.bytes()}));
        json!({"name":self.name,"experts":self.experts.iter().map(Expert::summary).collect::<Vec<_>>(),"graph":self.graph,"variants":self.variants,"mixture":mixture})
    }
    pub fn load(path: &Path) -> Result<Self> {
        let p: Self = read_json(path, FILE_LIMIT)?;
        p.validate()?;
        Ok(p)
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        self.validate()?;
        write_json(path, self)
    }
}
