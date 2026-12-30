// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

use crate::{
    compat::Runner,
    graph::Graph,
    network::{Config, Network, Sample, parse_csv},
    project::{DATA, Expert, Project, check_memory, read_json, read_limited, write_json},
    system,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Instant,
};

#[derive(Serialize, Deserialize, Default)]
struct Recent {
    paths: Vec<PathBuf>,
}

#[derive(Default)]
struct Session {
    project: Option<Project>,
    file: Option<PathBuf>,
    csv: Option<Vec<Sample>>,
    recent: Recent,
}

#[derive(Default)]
pub struct Studio {
    home: PathBuf,
    session: Mutex<Session>,
    progress: Mutex<Value>,
    stop: AtomicBool,
    worker: Runner,
}

pub trait Files {
    fn choose(&self, extension: &str, save: bool) -> Option<PathBuf>;
}

fn number(v: &Value) -> Result<u32> {
    v.as_u64().and_then(|i| i.try_into().ok()).context("number")
}

fn string(v: &Value) -> Result<&str> {
    v.as_str().context("input")
}
fn graph(v: &Value) -> Result<Graph> {
    serde_json::from_value(v.clone()).context("graph")
}
fn read_config(v: &Value) -> Result<Config> {
    let c: Config = serde_json::from_value(v.clone()).context("config")?;
    c.validate().context("config")?;
    Ok(c)
}
fn safe_pick(files: &dyn Files, extension: &str, save: bool) -> Result<Option<PathBuf>> {
    let Some(mut file) = files.choose(extension, save) else {
        return Ok(None);
    };
    if save && file.extension().is_none() {
        file.set_extension(extension);
        ensure!(!file.exists(), "exists");
    }
    ensure!(
        file.extension()
            .and_then(|v| v.to_str())
            .is_some_and(|s| s.eq_ignore_ascii_case(extension)),
        "extension"
    );
    Ok(Some(file))
}

impl Studio {
    pub fn new(home: &Path) -> Result<Self> {
        std::fs::create_dir_all(home)?;
        let recent = read_json(&home.join("recent.json"), 65536).unwrap_or_default();
        Ok(Self {
            home: home.into(),
            session: Mutex::new(Session {
                recent,
                ..Default::default()
            }),
            ..Default::default()
        })
    }
    pub fn shutdown(&self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.worker.release();
    }
    fn remember(&self, s: &mut Session, path: PathBuf) -> bool {
        s.recent.paths.retain(|p| p != &path);
        s.recent.paths.insert(0, path.clone());
        s.recent.paths.truncate(8);
        s.file = Some(path);
        write_json(&self.home.join("recent.json"), &s.recent).is_ok()
    }
    fn summary(&self, s: &Session) -> Value {
        let recent: Vec<_> = s
            .recent
            .paths
            .iter()
            .take(8)
            .map(|p| p.file_name().unwrap_or_default().to_string_lossy())
            .collect();
        json!({"project":s.project.as_ref().map(Project::summary),"saved":s.file.is_some(),"recent":recent,
        "recovery":self.home.join("checkpoint.hren").is_file()})
    }
    fn train(&self, p: &mut Project, id: u32) -> Result<bool> {
        let idx = p
            .experts
            .iter()
            .position(|e| e.id == id)
            .context("missing_expert")?;
        let path = self.home.join("checkpoint.hren");
        let total = p.experts[idx].remaining;
        ensure!(total > 0 && !p.experts[idx].data.is_empty(), "dataset");
        let start = Instant::now();
        for done in 0..=total {
            let elapsed = start.elapsed().as_secs_f64();
            let e = &p.experts[idx];
            *self.progress.lock().unwrap() = json!({"done":done,"total":total,"elapsed":elapsed,
                "loss":e.model.loss,"rss":system::rss(),"eta":if done>0{Some(elapsed*((total-done) as f64)/(done as f64))}else{None}});
            let stop = self.stop.load(Ordering::Acquire) && done < total;
            let checkpoint = e.config.checkpoint;
            if stop
                || (checkpoint > 0
                    && done > 0
                    && (done.is_multiple_of(checkpoint) || done == total))
            {
                p.save(&path).context("checkpoint")?;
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

    /// The caller dispatches work off the window thread. Stop and progress never
    /// take the session lock, even while a dataset is being trained.
    pub fn request(&self, cmd: &str, v: &Value, files: &dyn Files) -> Result<Value> {
        match cmd {
            "progress" => return Ok(self.progress.lock().unwrap().clone()),
            "stop" => {
                self.stop.store(true, Ordering::Release);
                return Ok(json!(true));
            }
            "hardware" => {
                return Ok(json!({"hardware":system::hardware(),"worker":self.worker.status()}));
            }
            "release" => {
                self.worker.release()?;
                return Ok(self.worker.status());
            }
            "chat" => {
                let options: Vec<String> =
                    serde_json::from_value(v["options"].clone()).context("input")?;
                let answer = self.worker.run(
                    string(&v["question"])?,
                    string(&v["context"])?,
                    options,
                    number(&v["tokens"])? as usize,
                    v["cuda"] == true,
                )?;
                return Ok(answer);
            }
            _ => {}
        }
        let mut s = self
            .session
            .try_lock()
            .map_err(|_| anyhow::anyhow!("busy"))?;
        let mut stopped = false;
        let mut recent_ok = true;
        match cmd {
            "state" => {}
            "new" | "demo" => {
                let p = if cmd == "new" {
                    Project::new(string(&v["name"])?)?
                } else {
                    let mut demo = Project::demo()?;
                    if v["ru"] == true {
                        demo.name = "Поддержка".into();
                        for (e, name) in
                            demo.experts.iter_mut().zip(["Слова", "Написание", "Фразы"])
                        {
                            e.name = name.into();
                        }
                    }
                    demo
                };
                s.project = Some(p);
                s.file = None;
                s.csv = None;
            }
            "open" | "recent" | "recover" => {
                let file = match cmd {
                    "recent" => s
                        .recent
                        .paths
                        .get(number(&v["index"])? as usize)
                        .context("open")?
                        .clone(),
                    "recover" => self.home.join("checkpoint.hren"),
                    _ => {
                        let Some(file) = safe_pick(files, "hren", false)? else {
                            return Ok(Value::Null);
                        };
                        file
                    }
                };
                ensure!(
                    file.extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("hren")),
                    "extension"
                );
                let p = Project::load(&file)?;
                s.project = Some(p);
                s.csv = None;
                s.file = None;
                if cmd != "recover" {
                    recent_ok = self.remember(&mut s, file);
                }
            }
            "csv" => {
                let Some(path) = safe_pick(files, "csv", false)? else {
                    return Ok(Value::Null);
                };
                let bytes = read_limited(&path, 36 * 1024 * 1024)?;
                let rows = parse_csv(std::str::from_utf8(&bytes).context("csv")?).context("csv")?;
                let meta = json!({"name":path.file_name().unwrap_or_default().to_string_lossy(),"rows":rows.len()});
                s.csv = Some(rows);
                return Ok(meta);
            }
            "save" => {
                let p = s.project.as_mut().context("project")?;
                let draft = graph(&v["graph"])?;
                draft.check_draft(&p.experts)?;
                p.graph = draft;
                let file = if v["copy"] == true || s.file.is_none() {
                    let Some(path) = safe_pick(files, "hren", true)? else {
                        return Ok(Value::Null);
                    };
                    path
                } else {
                    s.file.clone().unwrap()
                };
                s.project.as_ref().unwrap().save(&file)?;
                recent_ok = self.remember(&mut s, file);
            }
            "validate" | "predict" => {
                let p = s.project.as_ref().context("project")?;
                let g = if let Some(id) = v["single"].as_u64() {
                    Graph::parallel(&[u32::try_from(id)?])
                } else {
                    graph(&v["graph"])?
                };
                if cmd == "validate" {
                    g.validate(&p.experts)?;
                    return Ok(json!(true));
                }
                let text = string(&v["text"])?;
                let result = g.run(&p.experts, text)?;
                let baseline = if v["compare"].is_number() {
                    Some(Graph::parallel(&[number(&v["compare"])?]).run(&p.experts, text)?)
                } else {
                    None
                };
                return Ok(json!({"result":result,"baseline":baseline,"rss":system::rss()}));
            }
            "export" => {
                let p = s.project.as_ref().context("project")?;
                let expert = p.by_id(number(&v["id"])?)?;
                ensure!(expert.model.epochs > 0, "untrained");
                let Some(file) = safe_pick(files, "expert", true)? else {
                    return Ok(Value::Null);
                };
                write_json(&file, &expert.model)?;
                return Ok(json!(true));
            }
            "add" | "train" | "resume" | "import" | "duplicate" | "remove" | "rename" => {
                self.stop.store(false, Ordering::Release);
                *self.progress.lock().unwrap() = Value::Null;
                check_memory(system::available(), 96 * 1024 * 1024)?;
                let mut p = s.project.as_ref().context("project")?.clone();
                p.graph = graph(&v["graph"])?;
                let mut train_id = None;
                match cmd {
                    "import" => {
                        let id = p.next_id()?;
                        let Some(path) = safe_pick(files, "expert", false)? else {
                            return Ok(Value::Null);
                        };
                        let model: Network = read_json(&path, 4 * 1024 * 1024)?;
                        model.validate().context("model")?;
                        ensure!(model.epochs > 0, "untrained");
                        let name = path
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .chars()
                            .take(48)
                            .collect::<String>();
                        let name = unique(&p, &name);
                        let config = Config {
                            epochs: 12,
                            rate: 0.01,
                            batch: 16,
                            optimizer: "adam".into(),
                            accumulation: 1,
                            checkpoint: 0,
                        };
                        p.experts.push(Expert {
                            id,
                            name,
                            model,
                            data: vec![],
                            config,
                            remaining: 0,
                        });
                    }
                    "duplicate" => {
                        let id = p.next_id()?;
                        let mut e = p.by_id(number(&v["id"])?)?.clone();
                        e.id = id;
                        e.name = unique(&p, &e.name);
                        p.experts.push(e);
                    }
                    "remove" => {
                        let id = number(&v["id"])?;
                        p.by_id(id)?;
                        p.experts.retain(|e| e.id != id);
                        p.graph.nodes.retain(|n| n.expert != Some(id));
                        p.graph.edges.retain(|e| {
                            [e.from, e.to]
                                .iter()
                                .all(|i| p.graph.nodes.iter().any(|n| n.id == *i))
                        });
                        if p.experts.is_empty() {
                            p.graph = Graph::default();
                        }
                    }
                    "rename" => {
                        let id = number(&v["id"])?;
                        p.experts
                            .iter_mut()
                            .find(|e| e.id == id)
                            .context("missing_expert")?
                            .name = string(&v["name"])?.trim().to_owned();
                    }
                    "resume" => train_id = Some(number(&v["id"])?),
                    _ => {
                        let config = read_config(&v["config"])?;
                        let data = match string(&v["source"])? {
                            "csv" => s.csv.clone().context("csv")?,
                            "example" => parse_csv(DATA)?,
                            "current" => p.by_id(number(&v["id"])?)?.data.clone(),
                            _ => bail!("dataset"),
                        };
                        let remaining = config.epochs;
                        if cmd == "add" {
                            let id = p.next_id()?;
                            let name = string(&v["name"])?.trim().to_string();
                            let model =
                                Network::new(string(&v["kind"])?, &data, 41 + u64::from(id))
                                    .context("dataset")?;
                            p.experts.push(Expert {
                                id,
                                name,
                                model,
                                data,
                                config,
                                remaining,
                            });
                            train_id = Some(id);
                        } else {
                            let id = number(&v["id"])?;
                            let e = p
                                .experts
                                .iter_mut()
                                .find(|e| e.id == id)
                                .context("missing_expert")?;
                            e.model.validate_samples(&data).context("incompatible")?;
                            e.data = data;
                            e.config = config;
                            e.remaining = remaining;
                            train_id = Some(id);
                        }
                    }
                }
                p.validate()?;
                if let Some(id) = train_id {
                    stopped = self.train(&mut p, id)?;
                }
                s.project = Some(p);
                s.csv = None;
            }
            _ => bail!("unknown"),
        }
        let mut response = self.summary(&s);
        response["stopped"] = json!(stopped);
        response["recent_ok"] = json!(recent_ok);
        Ok(response)
    }
}

fn unique(p: &Project, name: &str) -> String {
    let mut candidate = name.to_owned();
    for i in 2.. {
        if !p
            .experts
            .iter()
            .any(|e| e.name.to_lowercase() == candidate.to_lowercase())
        {
            break;
        }
        candidate = format!("{} ({i})", name.chars().take(54).collect::<String>());
    }
    candidate
}
