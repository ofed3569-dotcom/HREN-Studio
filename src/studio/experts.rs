// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

use super::{
    Files,
    capacity::{self, Budget},
    learning::{self, SelectedData, Split},
    request::{ExpertCommand, number, read_config, safe_pick, string},
};
use crate::{
    graph::Graph,
    network::{Architecture, Config, ModelEstimate, Network, Sample, stable_rate},
    project::{
        Expert, LearningState, MODEL_FILE_LIMIT, Project, check_memory, example_data, read_json,
        write_json_limited,
    },
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Mutation {
    Cancelled,
    Changed,
    Train(u32),
}

pub(super) fn export(p: &Project, v: &Value, files: &dyn Files) -> Result<Value> {
    let expert = p.by_id(number(&v["id"])?)?;
    let Some(file) = safe_pick(files, "expert", true)? else {
        return Ok(Value::Null);
    };
    check_memory(
        crate::system::available(),
        expert.model.bytes().saturating_mul(2),
    )?;
    write_json_limited(&file, &expert.model, MODEL_FILE_LIMIT)?;
    Ok(json!(true))
}

struct Plan {
    previous: Option<u32>,
    kind: String,
    data: Vec<Sample>,
    validation: Vec<Sample>,
    config: Config,
    architecture: Architecture,
    estimate: ModelEstimate,
    seed: u64,
    source: String,
    excluded: usize,
    unknown_targets: usize,
    target_tokens: usize,
}

fn plan(
    p: &Project,
    cmd: ExpertCommand,
    v: &Value,
    selected: Option<&SelectedData>,
) -> Result<Plan> {
    let previous = if cmd == ExpertCommand::Add {
        None
    } else {
        Some(number(&v["id"])?)
    };
    let existing = previous.map(|id| p.by_id(id)).transpose()?;
    let kind = if let Some(expert) = existing {
        expert.model.kind.clone()
    } else {
        string(&v["kind"])?.to_owned()
    };
    let config = if cmd == ExpertCommand::Resume {
        let expert = existing.context("missing_expert")?;
        ensure!(expert.remaining > 0, "dataset");
        expert.config.clone()
    } else {
        read_config(&v["config"])?
    };
    let default_id = if let Some(id) = previous {
        id
    } else {
        p.next_id()?
    };
    let seed = if v["seed"].is_null() {
        existing
            .and_then(|e| e.learning.as_ref().map(|l| l.seed))
            .unwrap_or(41 + u64::from(default_id))
    } else {
        u64::from(number(&v["seed"])?)
    };
    let source = if cmd == ExpertCommand::Resume {
        "current"
    } else {
        string(&v["source"])?
    };
    let validation_percent = if v["validationPercent"].is_null() {
        0
    } else {
        number(&v["validationPercent"])? as usize
    };
    ensure!(validation_percent <= 40, "config");
    let mut origin = source.to_owned();
    let mut split = if matches!(source, "current" | "feedback") {
        let expert = existing.context("missing_expert")?;
        let old = expert.learning.as_ref();
        let mut data = expert.data.clone();
        let mut validation = old
            .map(|state| state.validation.clone())
            .unwrap_or_default();
        origin = old
            .map(|state| state.source.clone())
            .unwrap_or_else(|| "legacy".into());
        if source == "feedback" {
            let sample: Sample = serde_json::from_value(v["sample"].clone()).context("feedback")?;
            expert
                .model
                .validate_samples(std::slice::from_ref(&sample))
                .context("incompatible")?;
            let key = expert.model.input_fingerprint(&sample.text)?;
            retain_other_inputs(&expert.model, &mut data, key)?;
            retain_other_inputs(&expert.model, &mut validation, key)?;
            data.push(sample);
            if !matches!(
                origin.as_str(),
                "self-images"
                    | "self-frames"
                    | "self-video"
                    | "image-classes"
                    | "deit-classes"
                    | "deit-images"
                    | "deit-frames"
                    | "deit-video"
            ) {
                origin = "feedback".into();
            }
        }
        Split {
            training: data,
            validation,
            excluded: 0,
        }
    } else if source == "example" {
        let data = example_data(&kind).context("dataset")?;
        learning::split(
            &kind,
            &data,
            &[],
            source,
            validation_percent,
            seed,
            existing,
        )?
    } else if learning::selected_source(source) {
        let data = selected
            .filter(|data| data.compatible(&kind, source))
            .context("dataset")?;
        learning::split(
            &kind,
            &data.rows,
            &data.groups,
            source,
            validation_percent,
            seed,
            existing,
        )?
    } else {
        bail!("dataset")
    };
    let (unknown_targets, target_tokens) = if learning::corpus_source(source) {
        learning::corpus_vocabulary(&mut split, existing.map(|expert| &expert.model))?
    } else {
        (0, 0)
    };
    let data = split.training;
    let validation = split.validation;
    ensure!(!data.is_empty(), "dataset");
    let (architecture, estimate) = if let Some(expert) = existing {
        let architecture = expert.model.architecture();
        if !v["architecture"].is_null() {
            ensure!(capacity::spec(v)? == architecture, "architecture_fixed");
        }
        let mut estimate = expert.model.estimate_model().context("model")?;
        estimate.rows = expert.model.training_rows(&data).context("incompatible")?;
        if !validation.is_empty() {
            expert
                .model
                .validate_samples(&validation)
                .context("incompatible")?;
        }
        (architecture, estimate)
    } else {
        let architecture = capacity::spec(v)?;
        let estimate =
            Network::estimate_training(&kind, &data, &architecture).context("architecture")?;
        (architecture, estimate)
    };
    let config = if cmd == ExpertCommand::Resume {
        config
    } else {
        learning::preset(&config, &v["profile"], estimate.rows, estimate.params)?
    };
    Ok(Plan {
        previous,
        kind,
        data,
        validation,
        config,
        architecture,
        estimate,
        seed,
        source: origin,
        excluded: split.excluded,
        unknown_targets,
        target_tokens,
    })
}

fn retain_other_inputs(model: &Network, rows: &mut Vec<Sample>, key: u64) -> Result<()> {
    let matches = rows
        .iter()
        .map(|row| model.input_fingerprint(&row.text).map(|value| value == key))
        .collect::<Result<Vec<_>>>()?;
    let mut matching = matches.into_iter();
    rows.retain(|_| !matching.next().expect("row counted"));
    Ok(())
}

pub(super) fn estimate(p: &Project, v: &Value, csv: Option<&SelectedData>) -> Result<Value> {
    let cmd = if v["id"].is_null() {
        ExpertCommand::Add
    } else {
        ExpertCommand::Train
    };
    let plan = plan(p, cmd, v, csv)?;
    let budget = Budget::with_validation(p, plan.previous, &plan.data, &plan.validation)?;
    let admission = budget.evaluate(&plan.estimate, &plan.config, &v["device"], None)?;
    let mut report = admission.report(&plan.architecture, &plan.estimate);
    report["trainingConfig"] = json!(plan.config);
    report["trainingSamples"] = json!(plan.data.len());
    report["validationSamples"] = json!(plan.validation.len());
    report["excludedSamples"] = json!(plan.excluded);
    report["unknownTargets"] = json!(plan.unknown_targets);
    report["targetTokens"] = json!(plan.target_tokens);
    report["effectiveRate"] = json!(stable_rate(&plan.architecture, &plan.config));
    report["optimizerSteps"] = json!(
        plan.estimate
            .rows
            .div_ceil(
                plan.config
                    .batch
                    .saturating_mul(plan.config.accumulation)
                    .max(1)
            )
            .saturating_mul(plan.config.epochs)
    );
    if plan.previous.is_none() {
        report["suggested"] = json!(capacity::suggested(
            &budget,
            &plan.architecture,
            &plan.estimate,
            &plan.config,
            &v["device"],
            admission.gpu_report()
        ));
    }
    Ok(report)
}

/// Called before cloning the project and allocating any new parameter arrays.
pub(super) fn admit_training(
    p: &Project,
    cmd: ExpertCommand,
    v: &Value,
    csv: Option<&SelectedData>,
) -> Result<()> {
    if matches!(
        cmd,
        ExpertCommand::Add | ExpertCommand::Train | ExpertCommand::Resume
    ) {
        let plan = plan(p, cmd, v, csv)?;
        let cpu_only = !crate::network::Trainer::prefers_gpu(
            &v["device"],
            plan.estimate.rows,
            plan.estimate.params,
        )?;
        let unavailable =
            json!({"available":false,"adapter":null,"freeBytes":null,"budgetBytes":null});
        Budget::with_validation(p, plan.previous, &plan.data, &plan.validation)?
            .evaluate(
                &plan.estimate,
                &plan.config,
                &v["device"],
                cpu_only.then_some(&unavailable),
            )?
            .admit()?;
    }
    Ok(())
}

pub(super) fn apply(
    p: &mut Project,
    cmd: ExpertCommand,
    v: &Value,
    csv: Option<&SelectedData>,
    files: &dyn Files,
) -> Result<Mutation> {
    match cmd {
        ExpertCommand::Import => {
            let id = p.next_id()?;
            let Some(path) = safe_pick(files, "expert", false)? else {
                return Ok(Mutation::Cancelled);
            };
            let model: Network = read_json(&path, MODEL_FILE_LIMIT)?;
            model.validate().context("model")?;
            ensure!(model.epochs > 0, "untrained");
            let name = path
                .file_stem()
                .unwrap_or_default()
                .to_string_lossy()
                .chars()
                .take(48)
                .collect::<String>();
            let name = unique(p, &name);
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
                learning: None,
            });
        }
        ExpertCommand::Duplicate => {
            let id = p.next_id()?;
            let mut e = p.by_id(number(&v["id"])?)?.clone();
            e.id = id;
            e.name = unique(p, &e.name);
            p.experts.push(e);
        }
        ExpertCommand::Remove => {
            let id = number(&v["id"])?;
            p.by_id(id)?;
            p.experts.retain(|e| e.id != id);
            p.variants
                .retain(|v| !v.graph.nodes.iter().any(|n| n.expert == Some(id)));
            if p.mixture.as_ref().is_some_and(|m| m.experts.contains(&id)) {
                p.mixture = None;
                for n in &mut p.graph.nodes {
                    if n.mode.as_deref() == Some("mixture") {
                        n.mode = Some("mean".into());
                    }
                }
            }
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
        ExpertCommand::Rename => {
            let id = number(&v["id"])?;
            p.experts
                .iter_mut()
                .find(|e| e.id == id)
                .context("missing_expert")?
                .name = string(&v["name"])?.trim().to_owned();
        }
        ExpertCommand::Resume => return Ok(Mutation::Train(number(&v["id"])?)),
        ExpertCommand::Add | ExpertCommand::Train => {
            let plan = plan(p, cmd, v, csv)?;
            let data = plan.data;
            let config = plan.config;
            let remaining = config.epochs;
            let id = if cmd == ExpertCommand::Add {
                let id = p.next_id()?;
                let name = string(&v["name"])?.trim().to_string();
                let model = Network::new_training_architecture(
                    &plan.kind,
                    &data,
                    plan.seed,
                    plan.architecture,
                )
                .map_err(|error| {
                    if error.to_string() == "memory" {
                        error
                    } else {
                        error.context("architecture")
                    }
                })?;
                let mut learning = LearningState::new(plan.source, plan.seed, true);
                learning.validation = plan.validation;
                if !learning.validation.is_empty() {
                    model
                        .validate_samples(&learning.validation)
                        .context("incompatible")?;
                }
                p.experts.push(Expert {
                    id,
                    name,
                    model,
                    data,
                    config,
                    remaining,
                    learning: Some(learning),
                });
                id
            } else {
                let id = number(&v["id"])?;
                let e = p
                    .experts
                    .iter_mut()
                    .find(|e| e.id == id)
                    .context("missing_expert")?;
                let learning = e.ensure_learning()?;
                learning.source = plan.source;
                learning.seed = plan.seed;
                learning.validation = plan.validation;
                learning.history.clear();
                e.model.enable_stable_updates();
                e.data = data;
                e.config = config;
                e.remaining = remaining;
                id
            };
            return Ok(Mutation::Train(id));
        }
    }
    Ok(Mutation::Changed)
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

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    struct Cancel;

    impl Files for Cancel {
        fn choose(&self, _extension: &str, _save: bool) -> Option<PathBuf> {
            None
        }
    }

    fn project_with_expert() -> Project {
        let mut p = Project::new("Project").unwrap();
        let config = json!({
            "epochs":2, "batch":2, "rate":0.01, "optimizer":"adam",
            "accumulation":1, "checkpoint":0
        });
        let data = vec![
            Sample {
                text: "apple".into(),
                label: "food".into(),
            },
            Sample {
                text: "train".into(),
                label: "transport".into(),
            },
        ];
        let selection = SelectedData {
            kind: "hybrid".into(),
            source: "csv".into(),
            rows: data,
            groups: vec![],
        };
        let result = apply(
            &mut p,
            ExpertCommand::Add,
            &json!({"config":config, "source":"csv", "kind":"hybrid", "name":" Expert "}),
            Some(&selection),
            &Cancel,
        )
        .unwrap();
        assert!(matches!(result, Mutation::Train(1)));
        assert_eq!(p.experts[0].name, "Expert");
        p.graph = Graph::parallel(&[1]);
        p.validate().unwrap();
        p
    }

    #[test]
    fn duplicate_preserves_model_data_and_training_plan() {
        let mut p = project_with_expert();
        let original = serde_json::to_value(&p.experts[0]).unwrap();
        let result = apply(
            &mut p,
            ExpertCommand::Duplicate,
            &json!({"id":1}),
            None,
            &Cancel,
        )
        .unwrap();
        assert!(matches!(result, Mutation::Changed));
        let copy = serde_json::to_value(&p.experts[1]).unwrap();
        assert_eq!(copy["name"], "Expert (2)");
        assert_eq!(copy["id"], 2);
        for key in ["model", "data", "config", "remaining"] {
            assert_eq!(copy[key], original[key]);
        }
        p.validate().unwrap();
    }

    #[test]
    fn remove_last_expert_clears_the_graph() {
        let mut p = project_with_expert();
        let result = apply(
            &mut p,
            ExpertCommand::Remove,
            &json!({"id":1}),
            None,
            &Cancel,
        )
        .unwrap();
        assert!(matches!(result, Mutation::Changed));
        assert!(p.experts.is_empty());
        assert!(p.graph.nodes.is_empty());
        assert!(p.graph.edges.is_empty());
        p.validate().unwrap();
    }

    #[test]
    fn cancelled_import_does_not_change_project() {
        let mut p = project_with_expert();
        let original = serde_json::to_vec(&p).unwrap();
        let result = apply(&mut p, ExpertCommand::Import, &Value::Null, None, &Cancel).unwrap();
        assert!(matches!(result, Mutation::Cancelled));
        assert_eq!(serde_json::to_vec(&p).unwrap(), original);
    }
}
