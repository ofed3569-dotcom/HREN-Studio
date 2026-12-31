// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

use crate::{
    network::mixture,
    project::{Mixture, Project},
    system,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

#[derive(Default)]
pub(super) struct Training {
    progress: Mutex<Value>,
    stop: AtomicBool,
}

fn checkpoint_due(done: usize, total: usize, interval: usize, stop: bool) -> bool {
    stop || (interval > 0 && done > 0 && (done.is_multiple_of(interval) || done == total))
}

impl Training {
    pub(super) fn reset(&self) {
        self.stop.store(false, Ordering::Release);
        *self.progress.lock().unwrap() = Value::Null;
    }

    pub(super) fn stop(&self) {
        self.stop.store(true, Ordering::Release);
    }

    pub(super) fn progress(&self) -> Value {
        self.progress.lock().unwrap().clone()
    }

    /// Work on a private candidate until the gate and every expert are valid.
    pub(super) fn joint(&self, p: &mut Project) -> Result<()> {
        const EPOCHS: usize = 8;
        let ids = p.graph.parallel_members(&p.experts)?;
        if p.variants.iter().any(|v| v.graph.uses_gate()) {
            ensure!(
                p.mixture.as_ref().is_some_and(|m| m.experts == ids),
                "mixture_variant"
            );
        }
        let mut data = vec![];
        let mut seen = std::collections::BTreeMap::new();
        let mut models = vec![];
        let mut bytes = 0;
        for &id in &ids {
            let e = p.by_id(id)?;
            ensure!(e.remaining == 0, "paused");
            models.push(e.model.clone());
            for sample in &e.data {
                if let Some(label) = seen.insert(&sample.text, &sample.label) {
                    ensure!(label == &sample.label, "conflict");
                } else {
                    bytes += sample.text.len() + sample.label.len();
                    ensure!(data.len() < 2000 && bytes <= 4 * 1024 * 1024, "joint_limit");
                    data.push(sample.clone());
                }
            }
        }
        ensure!(!data.is_empty(), "dataset");
        let labels: std::collections::BTreeSet<_> = data.iter().map(|s| &s.label).collect();
        ensure!(labels.len() == models[0].labels.len(), "dataset");
        let start = Instant::now();
        let report = |done: usize, loss: Option<f32>| {
            let elapsed = start.elapsed().as_secs_f64();
            let eta = (done > 0).then(|| elapsed * (EPOCHS - done) as f64 / done as f64);
            *self.progress.lock().unwrap() = json!({"done":done,"total":EPOCHS,"elapsed":elapsed,
                  "loss":loss,"rss":system::rss(),"eta":eta});
        };
        report(0, None);
        let gate = mixture::train(
            &mut models,
            &data,
            EPOCHS,
            || self.stop.load(Ordering::Acquire),
            |done, loss| report(done, Some(loss)),
        )
        .map_err(|error| match error.to_string().as_str() {
            "Mixture training exceeds the CPU work limit" => anyhow::anyhow!("joint_limit"),
            "cancelled" => error,
            _ => error.context("train"),
        })?;
        ensure!(!self.stop.load(Ordering::Acquire), "cancelled");
        for (id, model) in ids.iter().zip(models) {
            p.experts
                .iter_mut()
                .find(|e| e.id == *id)
                .context("missing_expert")?
                .model = model;
        }
        p.mixture = Some(Mixture { experts: ids, gate });
        p.graph
            .nodes
            .iter_mut()
            .find(|n| n.kind == "aggregate")
            .context("mixture_shape")?
            .mode = Some("mixture".into());
        p.graph.validate_with(&p.experts, p.mixture.as_ref())
    }

    pub(super) fn run(&self, p: &mut Project, id: u32, path: &Path) -> Result<bool> {
        let idx = p
            .experts
            .iter()
            .position(|e| e.id == id)
            .context("missing_expert")?;
        let total = p.experts[idx].remaining;
        ensure!(total > 0 && !p.experts[idx].data.is_empty(), "dataset");
        let start = Instant::now();
        for done in 0..=total {
            let elapsed = start.elapsed().as_secs_f64();
            let e = &p.experts[idx];
            *self.progress.lock().unwrap() = json!({"done":done,"total":total,"elapsed":elapsed,
                "loss":e.model.loss,"rss":system::rss(),"eta":if done>0{Some(elapsed*((total-done) as f64)/(done as f64))}else{None}});
            let stop = self.stop.load(Ordering::Acquire) && done < total;
            if checkpoint_due(done, total, e.config.checkpoint, stop) {
                p.save(path).context("checkpoint")?;
            }
            if stop || done == total {
                return Ok(stop);
            }
            let e = &mut p.experts[idx];
            e.model.train_epoch(&e.data, &e.config).context("train")?;
            e.remaining -= 1;
        }
        unreachable!()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        network::{Config, Network, Sample},
        project::Expert,
    };

    #[test]
    fn checkpoints_follow_epoch_boundaries_and_stop() {
        assert!(!checkpoint_due(0, 5, 2, false));
        assert!(!checkpoint_due(1, 5, 2, false));
        assert!(checkpoint_due(2, 5, 2, false));
        assert!(checkpoint_due(5, 5, 2, false));
        assert!(!checkpoint_due(5, 5, 0, false));
        assert!(checkpoint_due(0, 5, 0, true));
    }

    #[test]
    fn training_consumes_remaining_epochs_and_updates_progress() {
        let samples = vec![
            Sample {
                text: "apple".into(),
                label: "food".into(),
            },
            Sample {
                text: "train".into(),
                label: "transport".into(),
            },
        ];
        let model = Network::new("word", &samples, 1).unwrap();
        let mut project = Project::new("Training test").unwrap();
        project.experts.push(Expert {
            id: 1,
            name: "Expert".into(),
            model,
            data: samples,
            config: Config {
                epochs: 2,
                batch: 2,
                rate: 0.01,
                optimizer: "adam".into(),
                accumulation: 1,
                checkpoint: 0,
            },
            remaining: 2,
        });
        let training = Training::default();
        training.stop();
        training.reset();
        assert!(training.progress().is_null());
        // Checkpointing is disabled for this test, so no file is created.
        assert!(
            !training
                .run(&mut project, 1, Path::new("unused.hren"))
                .unwrap()
        );
        assert_eq!(project.experts[0].remaining, 0);
        assert_eq!(project.experts[0].model.epochs, 2);
        assert_eq!(training.progress()["done"], json!(2));
        assert_eq!(training.progress()["total"], json!(2));
        assert!(training.progress()["loss"].as_f64().unwrap().is_finite());
    }
}
