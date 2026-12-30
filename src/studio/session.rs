// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

use super::{
    Files,
    experts::{self, Mutation},
    request::{SessionCommand, graph, number, safe_pick, string},
    training::Training,
};
use crate::{
    graph::Graph,
    network::{Sample, parse_csv},
    project::{Project, check_memory, read_json, read_limited, write_json},
    system,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Default)]
struct Recent {
    paths: Vec<PathBuf>,
}

#[derive(Default)]
pub(super) struct Session {
    home: PathBuf,
    project: Option<Project>,
    file: Option<PathBuf>,
    csv: Option<Vec<Sample>>,
    recent: Recent,
}

impl Session {
    pub(super) fn new(home: &Path) -> Result<Self> {
        std::fs::create_dir_all(home)?;
        let recent = read_json(&home.join("recent.json"), 65536).unwrap_or_default();
        Ok(Self {
            home: home.into(),
            recent,
            ..Default::default()
        })
    }

    fn checkpoint_path(&self) -> PathBuf {
        self.home.join("checkpoint.hren")
    }

    fn remember(&mut self, path: PathBuf) -> bool {
        self.recent.paths.retain(|p| p != &path);
        self.recent.paths.insert(0, path.clone());
        self.recent.paths.truncate(8);
        self.file = Some(path);
        write_json(&self.home.join("recent.json"), &self.recent).is_ok()
    }

    fn summary(&self) -> Value {
        let recent: Vec<_> = self
            .recent
            .paths
            .iter()
            .take(8)
            .map(|p| p.file_name().unwrap_or_default().to_string_lossy())
            .collect();
        json!({"project":self.project.as_ref().map(Project::summary),"saved":self.file.is_some(),"recent":recent,
        "recovery":self.checkpoint_path().is_file()})
    }

    pub(super) fn request(
        &mut self,
        cmd: SessionCommand,
        v: &Value,
        files: &dyn Files,
        training: &Training,
    ) -> Result<Value> {
        let mut stopped = false;
        let mut recent_ok = true;
        match cmd {
            SessionCommand::State => {}
            SessionCommand::New | SessionCommand::Demo => {
                let p = if cmd == SessionCommand::New {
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
                self.project = Some(p);
                self.file = None;
                self.csv = None;
            }
            SessionCommand::Open | SessionCommand::Recent | SessionCommand::Recover => {
                let file = match cmd {
                    SessionCommand::Recent => self
                        .recent
                        .paths
                        .get(number(&v["index"])? as usize)
                        .context("open")?
                        .clone(),
                    SessionCommand::Recover => self.checkpoint_path(),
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
                self.project = Some(p);
                self.csv = None;
                self.file = None;
                if cmd != SessionCommand::Recover {
                    recent_ok = self.remember(file);
                }
            }
            SessionCommand::Csv => {
                let Some(path) = safe_pick(files, "csv", false)? else {
                    return Ok(Value::Null);
                };
                let bytes = read_limited(&path, 36 * 1024 * 1024)?;
                let rows = parse_csv(std::str::from_utf8(&bytes).context("csv")?).context("csv")?;
                let meta = json!({"name":path.file_name().unwrap_or_default().to_string_lossy(),"rows":rows.len()});
                self.csv = Some(rows);
                return Ok(meta);
            }
            SessionCommand::Save => {
                let p = self.project.as_mut().context("project")?;
                let draft = graph(&v["graph"])?;
                draft.check_draft(&p.experts)?;
                p.graph = draft;
                let file = if v["copy"] == true || self.file.is_none() {
                    let Some(path) = safe_pick(files, "hren", true)? else {
                        return Ok(Value::Null);
                    };
                    path
                } else {
                    self.file.clone().unwrap()
                };
                self.project.as_ref().unwrap().save(&file)?;
                recent_ok = self.remember(file);
            }
            SessionCommand::Validate | SessionCommand::Predict => {
                let p = self.project.as_ref().context("project")?;
                let g = if let Some(id) = v["single"].as_u64() {
                    Graph::parallel(&[u32::try_from(id)?])
                } else {
                    graph(&v["graph"])?
                };
                if cmd == SessionCommand::Validate {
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
            SessionCommand::Export => {
                let p = self.project.as_ref().context("project")?;
                return experts::export(p, v, files);
            }
            SessionCommand::Expert(command) => {
                training.reset();
                check_memory(system::available(), 96 * 1024 * 1024)?;
                let mut p = self.project.as_ref().context("project")?.clone();
                p.graph = graph(&v["graph"])?;
                let mutation = experts::apply(&mut p, command, v, self.csv.as_deref(), files)?;
                if matches!(mutation, Mutation::Cancelled) {
                    return Ok(Value::Null);
                }
                p.validate()?;
                if let Mutation::Train(id) = mutation {
                    stopped = training.run(&mut p, id, &self.checkpoint_path())?;
                }
                self.project = Some(p);
                self.csv = None;
            }
            SessionCommand::Unknown => bail!("unknown"),
        }
        let mut response = self.summary();
        response["stopped"] = json!(stopped);
        response["recent_ok"] = json!(recent_ok);
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Cancel;

    impl Files for Cancel {
        fn choose(&self, _extension: &str, _save: bool) -> Option<PathBuf> {
            None
        }
    }

    #[test]
    fn new_project_clears_previous_file_and_dataset() {
        let mut session = Session {
            file: Some(PathBuf::from("previous.hren")),
            csv: Some(vec![]),
            ..Default::default()
        };
        let response = session
            .request(
                SessionCommand::New,
                &json!({"name":" New "}),
                &Cancel,
                &Training::default(),
            )
            .unwrap();
        assert_eq!(response["project"]["name"], "New");
        assert_eq!(response["saved"], false);
        assert_eq!(response["stopped"], false);
        assert_eq!(response["recent_ok"], true);
        assert!(session.csv.is_none());
        assert!(session.file.is_none());
    }

    #[test]
    fn cancelled_open_leaves_session_unchanged() {
        let mut session = Session {
            project: Some(Project::new("Original").unwrap()),
            file: Some(PathBuf::from("original.hren")),
            ..Default::default()
        };
        let response = session
            .request(
                SessionCommand::Open,
                &Value::Null,
                &Cancel,
                &Training::default(),
            )
            .unwrap();
        assert!(response.is_null());
        assert_eq!(session.project.unwrap().name, "Original");
        assert_eq!(session.file.unwrap(), PathBuf::from("original.hren"));
    }
}
