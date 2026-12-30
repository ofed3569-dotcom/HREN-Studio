// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

use crate::{project::Project, system};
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
