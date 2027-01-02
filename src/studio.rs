// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

mod capacity;
mod evaluation;
mod experts;
mod goal;
mod learning;
mod recovery;
mod request;
mod session;
mod training;
mod video;
mod vision;
mod visual;
mod web;

use crate::{compat::Runner, system};
use anyhow::{Context, Result};
use request::{Command, number, string};
use serde_json::{Value, json};
use session::Session;
use std::{
    path::{Path, PathBuf},
    sync::Mutex,
};
use training::Training;

#[derive(Default)]
pub struct Studio {
    session: Mutex<Session>,
    training: Training,
    worker: Runner,
}

pub trait Files {
    fn choose(&self, extension: &str, save: bool) -> Option<PathBuf>;
    fn choose_folder(&self) -> Option<PathBuf> {
        None
    }
    fn choose_image(&self) -> Option<PathBuf> {
        self.choose("png", false)
    }
    fn choose_video(&self) -> Option<PathBuf> {
        self.choose("mp4", false)
    }
}

impl Studio {
    pub fn new(home: &Path) -> Result<Self> {
        Ok(Self {
            session: Mutex::new(Session::new(home)?),
            ..Default::default()
        })
    }

    pub fn shutdown(&self) {
        self.training.stop();
        let _ = self.worker.release();
    }

    /// The caller dispatches work off the window thread. Stop and progress never
    /// take the session lock, even while a dataset is being trained.
    pub fn request(&self, cmd: &str, v: &Value, files: &dyn Files) -> Result<Value> {
        match Command::parse(cmd) {
            Command::Progress => Ok(self.training.progress()),
            Command::Stop => {
                self.training.stop();
                Ok(json!(true))
            }
            Command::Hardware => {
                let mut hardware = system::hardware();
                hardware["trainingGpu"] = json!(crate::network::Trainer::adapter());
                Ok(json!({"hardware":hardware,"worker":self.worker.status()}))
            }
            Command::Release => {
                self.worker.release()?;
                Ok(self.worker.status())
            }
            Command::Chat => {
                let options: Vec<String> =
                    serde_json::from_value(v["options"].clone()).context("input")?;
                self.worker.run(
                    string(&v["question"])?,
                    string(&v["context"])?,
                    options,
                    number(&v["tokens"])? as usize,
                    v["cuda"] == true,
                )
            }
            Command::Session(command) => {
                let mut session = self
                    .session
                    .try_lock()
                    .map_err(|_| anyhow::anyhow!("busy"))?;
                session.request(command, v, files, &self.training)
            }
        }
    }
}
