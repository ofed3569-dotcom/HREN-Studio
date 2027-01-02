// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

use super::goal::{self, GoalConfig, GoalReport};
use crate::{
    graph::Graph,
    network::{Assessment, Network, Sample, Trainer, mixture},
    project::{EpochQuality, Expert, Mixture, Project},
    system,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    cell::Cell,
    path::Path,
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

#[derive(Default)]
pub(super) struct Training {
    progress: Mutex<Value>,
    stop: AtomicBool,
}

fn checkpoint_due(done: usize, total: usize, interval: usize, stop: bool) -> bool {
    stop || (interval > 0 && done > 0 && (done.is_multiple_of(interval) || done == total))
}

fn device_error(error: &anyhow::Error) -> bool {
    matches!(
        error.to_string().as_str(),
        "gpu_failed" | "gpu_memory" | "gpu_size" | "gpu_unavailable"
    )
}

fn training_error(error: anyhow::Error) -> anyhow::Error {
    if device_error(&error) || matches!(error.to_string().as_str(), "memory" | "cancelled") {
        error
    } else {
        error.context("train")
    }
}

/// A fixed, reproducible monitor subset caps the extra inference work even
/// for a very wide GPU-trained model. Metrics always report the rows used.
fn assess(
    model: &Network,
    data: &[Sample],
    stop: &impl Fn() -> bool,
) -> Result<Option<Assessment>> {
    if data.is_empty() {
        return Ok(None);
    }
    let budget = (64_000_000usize / model.params().max(1)).clamp(1, 256);
    let sample_count = data.len().min(budget);
    let mut samples = Vec::new();
    let mut rows = 0;
    for index in 0..sample_count {
        let row = &data[index * data.len() / sample_count];
        let work = if model.is_reply() {
            row.label.split_whitespace().count() + 1
        } else {
            1
        };
        if rows + work > budget {
            continue;
        }
        rows += work;
        samples.push(row.clone());
    }
    if samples.is_empty() {
        return Ok(None);
    }
    model.assess(&samples, stop).map(Some)
}

fn quality(status: &mut Value, expert: &Expert) {
    status["effectiveRate"] = json!(expert.model.effective_rate(&expert.config));
    if let Some(state) = &expert.learning {
        status["validationSamples"] = json!(state.validation.len());
        if let Some(last) = state.history.last() {
            status["trainMetrics"] = json!(last.train);
            status["validationMetrics"] = json!(last.validation);
            status["qualityEpoch"] = json!(last.epoch);
        }
    }
}

impl Training {
    pub(super) fn start_preparation(&self) -> &AtomicBool {
        self.reset();
        &self.stop
    }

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

    pub(super) fn goal(
        &self,
        p: &mut Project,
        graph: &Graph,
        task: &str,
        data: &[Sample],
        config: GoalConfig,
    ) -> Result<Value> {
        let start = Instant::now();
        let report = |value: &GoalReport| {
            let mut status = json!(value);
            status["elapsed"] = json!(start.elapsed().as_secs_f64());
            status["rss"] = json!(system::rss());
            status["device"] = json!("cpu");
            *self.progress.lock().unwrap() = status;
        };
        let result = goal::train(
            p,
            graph,
            task,
            data,
            config,
            &|| self.stop.load(Ordering::Acquire),
            &report,
        )?;
        report(&result);
        Ok(self.progress())
    }

    /// Work on a private candidate until the gate and every expert are valid.
    pub(super) fn joint(&self, p: &mut Project, device: &Value) -> Result<Value> {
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
        let params = models.iter().map(|model| model.params()).sum::<usize>();
        let mut trainer = Trainer::select_for(device, data.len(), params)?;
        let mut fallback = None::<String>;
        let gate = loop {
            let report = |done: usize, loss: Option<f32>| {
                let elapsed = start.elapsed().as_secs_f64();
                let eta = (done > 0).then(|| elapsed * (EPOCHS - done) as f64 / done as f64);
                let mut status = json!({"done":done,"total":EPOCHS,"elapsed":elapsed,
                      "loss":loss,"rss":system::rss(),"eta":eta});
                if let Some(reason) = fallback.as_ref() {
                    status["fallback"] = json!(reason);
                }
                trainer.attach(&mut status);
                *self.progress.lock().unwrap() = status;
            };
            report(0, None);
            match mixture::train_with(
                &mut models,
                &data,
                EPOCHS,
                || self.stop.load(Ordering::Acquire),
                |done, loss| report(done, Some(loss)),
                &trainer,
            ) {
                Ok(gate) => break gate,
                Err(error) if device_error(&error) && trainer.fallback_to_cpu() => {
                    fallback = Some(error.to_string());
                }
                Err(error)
                    if error.to_string() == "Mixture training exceeds the CPU work limit" =>
                {
                    return Err(anyhow::anyhow!("joint_limit"));
                }
                Err(error) => return Err(training_error(error)),
            }
        };
        ensure!(!self.stop.load(Ordering::Acquire), "cancelled");
        for (id, model) in ids.iter().zip(models) {
            let expert = p
                .experts
                .iter_mut()
                .find(|e| e.id == *id)
                .context("missing_expert")?;
            expert.ensure_learning()?;
            expert.model = model;
            expert.record_training(&data)?;
            let state = expert.ensure_learning()?;
            state.source = "joint".into();
            state.validation.clear();
            state.history.clear();
        }
        p.mixture = Some(Mixture { experts: ids, gate });
        p.graph
            .nodes
            .iter_mut()
            .find(|n| n.kind == "aggregate")
            .context("mixture_shape")?
            .mode = Some("mixture".into());
        p.graph.validate_with(&p.experts, p.mixture.as_ref())?;
        Ok(self.progress())
    }

    /// Train each independently initialized demo expert in sequence. The
    /// session is replaced only once the entire candidate network succeeds.
    pub(super) fn demo(&self, p: &mut Project, device: &Value) -> Result<Value> {
        let start = Instant::now();
        let total = p.experts.iter().map(|e| e.remaining).sum::<usize>();
        let largest = p
            .experts
            .iter()
            .try_fold((0usize, 0usize), |largest, e| -> Result<_> {
                let rows = e.model.training_rows(&e.data)?;
                let work = (rows, e.model.params());
                Ok(
                    if work.0.saturating_mul(work.1) > largest.0.saturating_mul(largest.1) {
                        work
                    } else {
                        largest
                    },
                )
            })?;
        let mut trainer = Trainer::select_for(device, largest.0, largest.1)?;
        let mut fallback = None::<String>;
        let mut done = 0usize;
        for e in &mut p.experts {
            while e.remaining > 0 {
                ensure!(!self.stop.load(Ordering::Acquire), "cancelled");
                let elapsed = start.elapsed().as_secs_f64();
                let mut status = json!({"done":done,"total":total,"elapsed":elapsed,"expert":e.name,
                    "loss":e.model.loss,"rss":system::rss(),
                    "eta":(done>0).then(||elapsed*(total-done) as f64/done as f64)});
                if let Some(reason) = fallback.as_ref() {
                    status["fallback"] = json!(reason);
                }
                trainer.attach(&mut status);
                *self.progress.lock().unwrap() = status;
                let result =
                    e.model
                        .train_epoch_with_control(&e.data, &e.config, &trainer, &|| {
                            self.stop.load(Ordering::Acquire)
                        });
                if let Err(error) = result {
                    if device_error(&error) && trainer.fallback_to_cpu() {
                        fallback = Some(error.to_string());
                        continue;
                    }
                    return Err(training_error(error));
                }
                if e.model.epochs == 1 {
                    e.record_current_training()?;
                }
                e.remaining -= 1;
                done += 1;
            }
        }
        ensure!(!self.stop.load(Ordering::Acquire), "cancelled");
        p.validate()?;
        p.graph.validate_with(&p.experts, p.mixture.as_ref())?;
        let mut status = json!({"done":done,"total":total,"elapsed":start.elapsed().as_secs_f64(),"rss":system::rss(),"eta":0.0});
        if let Some(reason) = fallback.as_ref() {
            status["fallback"] = json!(reason);
        }
        trainer.attach(&mut status);
        *self.progress.lock().unwrap() = status.clone();
        Ok(status)
    }

    pub(super) fn run(
        &self,
        p: &mut Project,
        id: u32,
        path: &Path,
        device: &Value,
    ) -> Result<bool> {
        let idx = p
            .experts
            .iter()
            .position(|e| e.id == id)
            .context("missing_expert")?;
        let total = p.experts[idx].remaining;
        ensure!(total > 0 && !p.experts[idx].data.is_empty(), "dataset");
        let start = Instant::now();
        let model = &p.experts[idx].model;
        let rows = model.training_rows(&p.experts[idx].data)?;
        let config = &p.experts[idx].config;
        let mut trainer = Trainer::select_for_model(
            device,
            model,
            rows,
            config.batch.saturating_mul(config.accumulation),
        )?;
        let mut fallback = None::<String>;
        for done in 0..=total {
            let elapsed = start.elapsed().as_secs_f64();
            let e = &p.experts[idx];
            let mut status = json!({"done":done,"total":total,"elapsed":elapsed,
                "loss":e.model.loss,"rss":system::rss(),"eta":if done>0{Some(elapsed*((total-done) as f64)/(done as f64))}else{None}});
            quality(&mut status, e);
            if let Some(reason) = fallback.as_ref() {
                status["fallback"] = json!(reason);
            }
            trainer.attach(&mut status);
            *self.progress.lock().unwrap() = status;
            let stop = self.stop.load(Ordering::Acquire) && done < total;
            if checkpoint_due(done, total, e.config.checkpoint, stop) {
                p.save(path).context("checkpoint")?;
            }
            if stop || done == total {
                return Ok(stop);
            }
            loop {
                let updated = Cell::new(Instant::now());
                let report = |processed: usize, count: usize, loss: f32| {
                    let now = Instant::now();
                    if processed != count
                        && now.duration_since(updated.get()) < Duration::from_millis(100)
                    {
                        return;
                    }
                    updated.set(now);
                    let completed = done as f64 + processed as f64 / count.max(1) as f64;
                    let elapsed = now.duration_since(start).as_secs_f64();
                    let eta = (completed > 0.0)
                        .then(|| elapsed * (total as f64 - completed).max(0.0) / completed);
                    let mut status = json!({"done":done,"total":total,"epochRows":processed,"epochTotal":count,
                        "loss":loss,"elapsed":elapsed,"rss":system::rss(),"eta":eta});
                    if let Some(reason) = fallback.as_ref() {
                        status["fallback"] = json!(reason);
                    }
                    trainer.attach(&mut status);
                    *self.progress.lock().unwrap() = status;
                };
                let result = {
                    let e = &mut p.experts[idx];
                    e.model.train_epoch_with_progress(
                        &e.data,
                        &e.config,
                        &trainer,
                        &|| self.stop.load(Ordering::Acquire),
                        &report,
                    )
                };
                match result {
                    Ok(_) => {
                        let expert = &mut p.experts[idx];
                        expert.remaining -= 1;
                        if done == 0 {
                            expert.record_current_training()?;
                        }
                        let stop = || self.stop.load(Ordering::Acquire);
                        let monitor = (|| -> Result<_> {
                            let train = assess(&expert.model, &expert.data, &stop)?;
                            let validation = if let Some(state) = &expert.learning {
                                assess(&expert.model, &state.validation, &stop)?
                            } else {
                                None
                            };
                            Ok((train, validation))
                        })();
                        match monitor {
                            Ok((train, validation)) => {
                                if validation.is_some() && done == 0 {
                                    expert.record_current_validation()?;
                                }
                                if train.is_some() || validation.is_some() {
                                    let epoch = expert.model.epochs;
                                    expert.ensure_learning()?.push_quality(EpochQuality {
                                        epoch,
                                        train,
                                        validation,
                                    });
                                }
                            }
                            Err(error) if error.to_string() == "cancelled" => {}
                            Err(error) => return Err(training_error(error)),
                        }
                        break;
                    }
                    Err(error) if error.to_string() == "cancelled" => {
                        // The network kept the last complete epoch. A partial
                        // epoch never overwrites a checkpoint or its optimizer.
                        p.save(path).context("checkpoint")?;
                        let mut status = json!({"done":done,"total":total,"epochRows":0,"epochTotal":rows,
                            "loss":p.experts[idx].model.loss,"elapsed":start.elapsed().as_secs_f64(),
                            "rss":system::rss(),"eta":null,"stopped":true});
                        quality(&mut status, &p.experts[idx]);
                        if let Some(reason) = fallback.as_ref() {
                            status["fallback"] = json!(reason);
                        }
                        trainer.attach(&mut status);
                        *self.progress.lock().unwrap() = status;
                        return Ok(true);
                    }
                    Err(error) if device_error(&error) && trainer.fallback_to_cpu() => {
                        // Retry the same epoch only in Auto mode; failed GPU
                        // work was transactional and has not mutated the model.
                        fallback = Some(error.to_string());
                        let mut status = json!({"done":done,"total":total,"epochRows":0,"epochTotal":rows,
                            "loss":p.experts[idx].model.loss,"elapsed":start.elapsed().as_secs_f64(),
                            "rss":system::rss(),"eta":null,"fallback":fallback});
                        trainer.attach(&mut status);
                        *self.progress.lock().unwrap() = status;
                    }
                    Err(error) => return Err(training_error(error)),
                }
            }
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
            learning: None,
        });
        let training = Training::default();
        training.stop();
        training.reset();
        assert!(training.progress().is_null());
        // Checkpointing is disabled for this test, so no file is created.
        assert!(
            !training
                .run(&mut project, 1, Path::new("unused.hren"), &Value::Null)
                .unwrap()
        );
        assert_eq!(project.experts[0].remaining, 0);
        assert_eq!(project.experts[0].model.epochs, 2);
        assert_eq!(training.progress()["done"], json!(2));
        assert_eq!(training.progress()["total"], json!(2));
        assert!(training.progress()["loss"].as_f64().unwrap().is_finite());
    }
}
