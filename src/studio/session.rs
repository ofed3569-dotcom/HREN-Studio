// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

use super::{
    Files, evaluation,
    experts::{self, Mutation},
    goal,
    learning::{self, SelectedData},
    recovery,
    request::{ExpertCommand, SessionCommand, graph, number, safe_pick, string},
    training::Training,
    video, vision, visual, web,
};
use crate::{
    graph::Graph,
    network::{parse_csv, parse_sequence_csv, parse_training_csv},
    project::{
        Project, Variant, check_memory, demo_plan, name_ok, read_json, read_limited, write_json,
    },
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
    csv: Option<SelectedData>,
    recent: Recent,
    checkpoint: Option<PathBuf>,
    replies: Option<crate::replies::ReplyModel>,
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
        let slots = recovery::list(&self.home);
        json!({"project":self.project.as_ref().map(Project::summary),"saved":self.file.is_some(),"recent":recent,
        "visionReady":vision::ready(&self.home),"recovery":!slots.is_empty(),"checkpoints":slots})
    }

    fn check_csv(&self, project: &Project, existing: bool, v: &Value) -> Result<()> {
        let source = v["source"].as_str().unwrap_or_default();
        if !learning::selected_source(source) {
            return Ok(());
        }
        let kind = if existing {
            &project.by_id(number(&v["id"])?)?.model.kind
        } else {
            string(&v["kind"])?
        };
        ensure!(
            self.csv
                .as_ref()
                .is_some_and(|data| data.compatible(kind, source)),
            "csv"
        );
        Ok(())
    }

    fn select_data(&mut self, data: SelectedData, name: &str) -> Value {
        let meta = data.metadata(name);
        self.csv = Some(data);
        meta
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
        let mut trained = Value::Null;
        match cmd {
            SessionCommand::State => {}
            SessionCommand::New | SessionCommand::Demo => {
                let p = if cmd == SessionCommand::New {
                    Project::new(string(&v["name"])?)?
                } else {
                    training.reset();
                    let scenario = if v["scenario"].is_null() {
                        "helpdesk"
                    } else {
                        string(&v["scenario"])?
                    };
                    let mut demo = demo_plan(scenario, v["ru"] == true)?;
                    check_memory(
                        system::available(),
                        96 * 1024 * 1024 + demo.working_bytes() * 3,
                    )?;
                    trained = training.demo(&mut demo, &v["device"])?;
                    demo
                };
                self.project = Some(p);
                self.checkpoint = None;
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
                    SessionCommand::Recover => recovery::selected(&self.home, v["slot"].as_str())?,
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
                self.checkpoint = None;
                self.project = Some(p);
                self.csv = None;
                self.file = None;
                if cmd != SessionCommand::Recover {
                    recent_ok = self.remember(file);
                }
            }
            SessionCommand::DropCheckpoint => {
                let slot = string(&v["slot"])?;
                ensure!(slot != "legacy", "checkpoint");
                let path = recovery::selected(&self.home, Some(slot))?;
                std::fs::remove_file(&path).context("checkpoint")?;
                if self.checkpoint.as_ref() == Some(&path) {
                    self.checkpoint = None
                }
                return Ok(json!(recovery::list(&self.home)));
            }
            SessionCommand::SaveVariant | SessionCommand::RemoveVariant => {
                let p = self.project.as_mut().context("project")?;
                let name = string(&v["name"])?.trim();
                name_ok(name)?;
                if cmd == SessionCommand::SaveVariant {
                    let graph = graph(&v["graph"])?;
                    graph.validate_with(&p.experts, p.mixture.as_ref())?;
                    if let Some(s) = p.variants.iter_mut().find(|s| s.name == name) {
                        s.graph = graph;
                    } else {
                        ensure!(p.variants.len() < 6, "variant_limit");
                        p.variants.push(Variant {
                            name: name.into(),
                            graph,
                        });
                    }
                } else {
                    let i = p
                        .variants
                        .iter()
                        .position(|v| v.name == name)
                        .context("name")?;
                    p.variants.remove(i);
                }
                return Ok(json!(p.variants));
            }
            SessionCommand::Reply => {
                let p = self.project.as_ref().context("project")?;
                let g = graph(&v["graph"])?;
                let text = string(&v["text"])?;
                let start = std::time::Instant::now();
                let result = g.run_with(&p.experts, text, p.mixture.as_ref())?;
                ensure!(
                    result.labels == ["Billing", "Delivery", "Returns"],
                    "reply_labels"
                );
                let max = result
                    .probabilities
                    .iter()
                    .copied()
                    .fold(f32::NEG_INFINITY, f32::max);
                let mut top = result
                    .probabilities
                    .iter()
                    .enumerate()
                    .filter(|(_, score)| **score == max);
                let class = top.next().context("no_result")?.0;
                ensure!(top.next().is_none(), "reply_tie");
                let label = &result.labels[class];
                let cold = self.replies.is_none();
                if cold {
                    check_memory(system::available(), 8 * 1024 * 1024)?;
                    self.replies = Some(crate::replies::ReplyModel::train().context("train")?);
                }
                let model = self.replies.as_ref().context("model")?;
                let answer = model
                    .generate(label, text, v["ru"] == true)
                    .context("no_result")?;
                return Ok(json!({"text":answer,"class":label,"cold":cold,
                    "generator_params":model.params(),"generator_bytes":model.bytes(),"result":result,
                    "elapsed_ms":start.elapsed().as_secs_f64()*1000.,"rss":system::rss()}));
            }
            SessionCommand::Evaluate => {
                let p = self.project.as_ref().context("project")?;
                check_memory(
                    system::available(),
                    96 * 1024 * 1024 + p.working_bytes().saturating_mul(2),
                )?;
                if v["single"].is_number() {
                    let id = number(&v["single"])?;
                    let kind = &p.by_id(id)?.model.kind;
                    let data = if v["demo"] == true
                        && matches!(kind.as_str(), "word" | "char" | "hybrid")
                    {
                        parse_csv(evaluation::EXAMPLES)?
                    } else {
                        let Some(file) = safe_pick(files, "csv", false)? else {
                            return Ok(Value::Null);
                        };
                        let bytes = read_limited(&file, 4 * 1024 * 1024)?;
                        parse_training_csv(std::str::from_utf8(&bytes).context("csv")?, kind)
                            .context("csv")?
                    };
                    return evaluation::compare_expert(p, id, &data);
                }
                let graph = graph(&v["graph"])?;
                if graph.is_flow(&p.experts) {
                    let (task, data) = if v["demo"] == true {
                        if let Some((kind, source)) = p.evaluation_example() {
                            (kind, parse_training_csv(source, kind)?)
                        } else {
                            ("class", parse_csv(evaluation::EXAMPLES)?)
                        }
                    } else {
                        let Some(file) = safe_pick(files, "csv", false)? else {
                            return Ok(Value::Null);
                        };
                        let bytes = read_limited(&file, 4 * 1024 * 1024)?;
                        evaluation::read_flow(std::str::from_utf8(&bytes).context("csv")?)?
                    };
                    return evaluation::compare_flow(p, &graph, task, &data);
                }
                let data = if v["demo"] == true {
                    parse_csv(evaluation::EXAMPLES)?
                } else {
                    let Some(file) = safe_pick(files, "csv", false)? else {
                        return Ok(Value::Null);
                    };
                    let bytes = read_limited(&file, 4 * 1024 * 1024)?;
                    parse_csv(std::str::from_utf8(&bytes).context("csv")?).context("csv")?
                };
                return evaluation::compare(p, &graph, &data);
            }
            SessionCommand::TrainMixture => {
                training.reset();
                let existing = self.project.as_ref().context("project")?;
                check_memory(
                    system::available(),
                    96 * 1024 * 1024 + existing.working_bytes().saturating_mul(3),
                )?;
                let mut p = existing.clone();
                p.graph = graph(&v["graph"])?;
                p.validate()?;
                trained = training.joint(&mut p, &v["device"])?;
                p.validate()?;
                self.project = Some(p);
                self.csv = None;
            }
            SessionCommand::TrainGoal => {
                training.reset();
                let existing = self.project.as_ref().context("project")?;
                let Some(file) = safe_pick(files, "csv", false)? else {
                    return Ok(Value::Null);
                };
                let bytes = read_limited(&file, 4 * 1024 * 1024)?;
                let (task, data) =
                    evaluation::read_flow(std::str::from_utf8(&bytes).context("csv")?)?;
                let config: goal::GoalConfig =
                    serde_json::from_value(v["config"].clone()).context("config")?;
                check_memory(
                    system::available(),
                    96 * 1024 * 1024 + existing.working_bytes().saturating_mul(4),
                )?;
                let mut p = existing.clone();
                let draft = graph(&v["graph"])?;
                p.graph = draft.clone();
                p.validate()?;
                trained = training.goal(&mut p, &draft, task, &data, config)?;
                stopped = trained["stopped"] == true;
                p.validate()?;
                self.project = Some(p);
                self.csv = None;
            }
            SessionCommand::Csv => {
                let source = v["source"].as_str().unwrap_or("csv");
                let extension = match source {
                    "csv" | "self-signal" => "csv",
                    "self-text" => "txt",
                    "self-vtt" => "vtt",
                    "self-srt" => "srt",
                    _ => bail!("dataset"),
                };
                let Some(path) = safe_pick(files, extension, false)? else {
                    return Ok(Value::Null);
                };
                let bytes = read_limited(&path, 36 * 1024 * 1024)?;
                let kind = if v["kind"].is_null() {
                    "hybrid"
                } else {
                    string(&v["kind"])?
                };
                let text = std::str::from_utf8(&bytes).context("csv")?;
                let rows = match source {
                    "csv" => parse_training_csv(text, kind).context("csv")?,
                    "self-signal" => {
                        ensure!(kind == "signal", "dataset");
                        parse_sequence_csv(text).context("csv")?
                    }
                    "self-text" => {
                        ensure!(kind == "reply", "dataset");
                        learning::corpus(text)?
                    }
                    "self-vtt" | "self-srt" => {
                        ensure!(kind == "reply", "dataset");
                        learning::corpus(&web::subtitles(text, extension)?)?
                    }
                    _ => unreachable!(),
                };
                return Ok(self.select_data(
                    SelectedData {
                        kind: kind.into(),
                        source: source.into(),
                        rows,
                        groups: vec![],
                    },
                    &path.file_name().unwrap_or_default().to_string_lossy(),
                ));
            }
            SessionCommand::LoadUrl => {
                ensure!(v["kind"] == "reply", "dataset");
                let document = web::load(string(&v["url"])?)?;
                let rows = learning::corpus(&document.text)?;
                let mut meta = self.select_data(
                    SelectedData {
                        kind: "reply".into(),
                        source: "self-url".into(),
                        rows,
                        groups: vec![],
                    },
                    &document.name,
                );
                meta["origin"] = json!(document.origin);
                return Ok(meta);
            }
            SessionCommand::InstallVision => {
                let path = match v["download"].as_bool() {
                    Some(true) => None,
                    Some(false) => {
                        let Some(path) = safe_pick(files, "safetensors", false)? else {
                            return Ok(Value::Null);
                        };
                        Some(path)
                    }
                    None => bail!("vision_install"),
                };
                vision::install(&self.home, path.as_deref())?;
                return Ok(json!({"ready":true}));
            }
            SessionCommand::ExportVisionTokens => {
                let Some(image) = files.choose_image() else {
                    return Ok(Value::Null);
                };
                let Some(output) = safe_pick(files, "json", true)? else {
                    return Ok(Value::Null);
                };
                ensure!(!output.exists(), "exists");
                let encoder = vision::Encoder::open(&self.home)?;
                encoder.export(&visual::decode(&image)?, &output)?;
                let mut meta = json!({});
                vision::describe(&mut meta);
                return Ok(meta);
            }
            SessionCommand::LoadImages => {
                let kind = string(&v["kind"])?;
                let source = string(&v["source"])?;
                ensure!(
                    matches!(
                        (kind, source),
                        (
                            "signal",
                            "self-images" | "self-frames" | "deit-images" | "deit-frames"
                        ) | ("signal-classifier", "image-classes" | "deit-classes")
                    ),
                    "dataset"
                );
                let stop = training.start_preparation();
                let Some(folder) = files.choose_folder() else {
                    return Ok(Value::Null);
                };
                let seed = u64::from(number(&v["seed"])?);
                let encoder = vision::Encoder::for_source(&self.home, source)?;
                let data = match visual::load_folder(&folder, source, seed, encoder.as_ref(), stop)
                {
                    Err(_) if stop.load(std::sync::atomic::Ordering::Acquire) => {
                        return Ok(Value::Null);
                    }
                    result => result?,
                };
                let count = data.files;
                let mut meta = self.select_data(
                    SelectedData {
                        kind: kind.into(),
                        source: source.into(),
                        rows: data.rows,
                        groups: data.groups,
                    },
                    &folder.file_name().unwrap_or_default().to_string_lossy(),
                );
                meta["files"] = json!(count);
                if encoder.is_some() {
                    vision::describe(&mut meta);
                }
                return Ok(meta);
            }
            SessionCommand::LoadVideo => {
                ensure!(v["kind"] == "signal", "dataset");
                let source = if v["source"].is_null() {
                    "self-video"
                } else {
                    string(&v["source"])?
                };
                ensure!(matches!(source, "self-video" | "deit-video"), "dataset");
                let stop = training.start_preparation();
                let Some(path) = files.choose_video() else {
                    return Ok(Value::Null);
                };
                let seed = u64::from(number(&v["seed"])?);
                let encoder = vision::Encoder::for_source(&self.home, source)?;
                let data = match video::load_video(&path, seed, encoder.as_ref(), stop) {
                    Err(_) if stop.load(std::sync::atomic::Ordering::Acquire) => {
                        return Ok(Value::Null);
                    }
                    result => result?,
                };
                let count = data.files;
                let mut meta = self.select_data(
                    SelectedData {
                        kind: "signal".into(),
                        source: source.into(),
                        rows: data.rows,
                        groups: data.groups,
                    },
                    &path.file_name().unwrap_or_default().to_string_lossy(),
                );
                meta["files"] = json!(count);
                if encoder.is_some() {
                    vision::describe(&mut meta);
                }
                return Ok(meta);
            }
            SessionCommand::ImageInput => {
                let p = self.project.as_ref().context("project")?;
                let expert = p.by_id(number(&v["id"])?)?;
                let source = expert
                    .learning
                    .as_ref()
                    .map(|state| state.source.as_str())
                    .unwrap_or_default();
                let mode = if vision::matches_input(expert.model.input_names()) {
                    "deit-classes"
                } else if matches!(
                    source,
                    "self-images" | "self-frames" | "self-video" | "image-classes"
                ) {
                    source
                } else if expert
                    .model
                    .input_names()
                    .iter()
                    .all(|field| field.starts_with("cell"))
                    && expert.model.input_names().len() == 48
                {
                    "image-classes"
                } else if expert
                    .model
                    .input_names()
                    .iter()
                    .all(|field| field.starts_with('p'))
                    && expert.model.input_names().len() == 24
                {
                    "self-images"
                } else if expert
                    .model
                    .input_names()
                    .iter()
                    .all(|field| field.starts_with('p'))
                    && expert.model.input_names().len() == 27
                {
                    "self-frames"
                } else {
                    bail!("image_source")
                };
                let Some(path) = files.choose_image() else {
                    return Ok(Value::Null);
                };
                let start = std::time::Instant::now();
                let encoder = vision::Encoder::for_source(&self.home, mode)?;
                let input = visual::image_input(&path, mode, encoder.as_ref())?;
                expert.model.input_fingerprint(&input)?;
                let mut reply = json!({"text":input,"name":path.file_name().unwrap_or_default().to_string_lossy()});
                if encoder.is_some() {
                    vision::describe(&mut reply);
                    reply["elapsedMs"] = json!(start.elapsed().as_secs_f64() * 1000.);
                }
                return Ok(reply);
            }
            SessionCommand::Estimate => {
                let p = self.project.as_ref().context("project")?;
                self.check_csv(p, !v["id"].is_null(), v)?;
                return experts::estimate(p, v, self.csv.as_ref());
            }
            SessionCommand::Save => {
                let p = self.project.as_mut().context("project")?;
                let draft = graph(&v["graph"])?;
                draft.check_draft(&p.experts)?;
                let file = if v["copy"] == true || self.file.is_none() {
                    let Some(path) = safe_pick(files, "hren", true)? else {
                        return Ok(Value::Null);
                    };
                    path
                } else {
                    self.file.clone().unwrap()
                };
                let previous = std::mem::replace(&mut p.graph, draft);
                if let Err(e) = p.save(&file) {
                    p.graph = previous;
                    return Err(e);
                }
                if self.file.is_some() && self.file.as_ref() != Some(&file) {
                    self.checkpoint = None;
                }

                recent_ok = self.remember(file);
            }
            SessionCommand::Validate | SessionCommand::Predict => {
                let p = self.project.as_ref().context("project")?;
                check_memory(
                    system::available(),
                    p.working_bytes().saturating_mul(2) + 32 * 1024 * 1024,
                )?;
                let g = if let Some(id) = v["single"].as_u64() {
                    Graph::parallel(&[u32::try_from(id)?])
                } else {
                    graph(&v["graph"])?
                };
                if cmd == SessionCommand::Validate {
                    g.validate_with(&p.experts, p.mixture.as_ref())?;
                    return Ok(json!(true));
                }
                let text = string(&v["text"])?;
                let result = g.run_with(&p.experts, text, p.mixture.as_ref())?;
                let baseline = if v["compare"].is_number() {
                    ensure!(!g.is_flow(&p.experts), "flow_eval");
                    let baseline =
                        Graph::parallel(&[number(&v["compare"])?]).run(&p.experts, text)?;
                    ensure!(
                        result.labels == baseline.labels && !baseline.probabilities.is_empty(),
                        "incompatible"
                    );
                    Some(baseline)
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
                let existing = self.project.as_ref().context("project")?;
                check_memory(
                    system::available(),
                    96 * 1024 * 1024 + existing.working_bytes().saturating_mul(3),
                )?;
                if matches!(command, ExpertCommand::Add | ExpertCommand::Train) {
                    self.check_csv(existing, command == ExpertCommand::Train, v)?;
                }
                experts::admit_training(existing, command, v, self.csv.as_ref())?;
                let mut p = existing.clone();
                p.graph = graph(&v["graph"])?;
                let mutation = experts::apply(&mut p, command, v, self.csv.as_ref(), files)?;
                if matches!(mutation, Mutation::Cancelled) {
                    return Ok(Value::Null);
                }
                p.validate()?;
                if let Mutation::Train(id) = mutation {
                    if self.checkpoint.is_none() {
                        self.checkpoint = Some(recovery::allocate(&self.home, &p.name)?);
                    }
                    stopped = training.run(
                        &mut p,
                        id,
                        self.checkpoint.as_deref().context("checkpoint")?,
                        &v["device"],
                    )?;
                    trained = training.progress();
                }
                self.project = Some(p);
                self.csv = None;
            }
            SessionCommand::Unknown => bail!("unknown"),
        }
        let mut response = self.summary();
        if !trained.is_null() {
            response["training"] = trained;
        }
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
            csv: Some(SelectedData {
                kind: "hybrid".into(),
                source: "csv".into(),
                rows: vec![],
                groups: vec![],
            }),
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
