// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

use super::{
    Files,
    capacity::{self, Budget},
    request::{ExpertCommand, number, read_config, safe_pick, string},
};
use crate::{
    graph::Graph,
    network::{Architecture, Config, ModelEstimate, Network, Sample},
    project::{
        Expert, MODEL_FILE_LIMIT, Project, check_memory, example_data, read_json,
        write_json_limited,
    },
};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::borrow::Cow;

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

struct Plan<'a> {
    previous: Option<u32>,
    kind: String,
    data: Cow<'a, [Sample]>,
    config: Config,
    architecture: Architecture,
    estimate: ModelEstimate,
}

fn plan<'a>(
    p: &'a Project,
    cmd: ExpertCommand,
    v: &Value,
    csv: Option<&'a [Sample]>,
) -> Result<Plan<'a>> {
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
    let data = if cmd == ExpertCommand::Resume {
        Cow::Borrowed(existing.context("missing_expert")?.data.as_slice())
    } else {
        match string(&v["source"])? {
            "csv" => Cow::Borrowed(csv.context("csv")?),
            "example" => Cow::Owned(example_data(&kind).context("dataset")?),
            "current" if existing.is_some() => {
                Cow::Borrowed(existing.context("missing_expert")?.data.as_slice())
            }
            _ => bail!("dataset"),
        }
    };
    let (architecture, estimate) = if let Some(expert) = existing {
        let architecture = expert.model.architecture();
        if !v["architecture"].is_null() {
            ensure!(capacity::spec(v)? == architecture, "architecture_fixed");
        }
        let mut estimate = expert.model.estimate_model().context("model")?;
        estimate.rows = expert.model.training_rows(&data).context("incompatible")?;
        (architecture, estimate)
    } else {
        let architecture = capacity::spec(v)?;
        // CSV/example parsing has already validated the dataset. At this
        // stage a failed shape calculation is an invalid/excessive topology.
        let estimate = Network::estimate(&kind, &data, &architecture).context("architecture")?;
        (architecture, estimate)
    };
    Ok(Plan {
        previous,
        kind,
        data,
        config,
        architecture,
        estimate,
    })
}

pub(super) fn estimate(p: &Project, v: &Value, csv: Option<&[Sample]>) -> Result<Value> {
    let cmd = if v["id"].is_null() {
        ExpertCommand::Add
    } else {
        ExpertCommand::Train
    };
    let plan = plan(p, cmd, v, csv)?;
    let budget = Budget::new(p, plan.previous, &plan.data)?;
    let admission = budget.evaluate(&plan.estimate, &plan.config, &v["device"], None)?;
    let mut report = admission.report(&plan.architecture, &plan.estimate);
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
    csv: Option<&[Sample]>,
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
        Budget::new(p, plan.previous, &plan.data)?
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
    csv: Option<&[Sample]>,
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
            let data = plan.data.into_owned();
            let config = plan.config;
            let remaining = config.epochs;
            let id = if cmd == ExpertCommand::Add {
                let id = p.next_id()?;
                let name = string(&v["name"])?.trim().to_string();
                let model = Network::new_architecture(
                    &plan.kind,
                    &data,
                    41 + u64::from(id),
                    plan.architecture,
                )
                .map_err(|error| {
                    if error.to_string() == "memory" {
                        error
                    } else {
                        error.context("architecture")
                    }
                })?;
                p.experts.push(Expert {
                    id,
                    name,
                    model,
                    data,
                    config,
                    remaining,
                });
                id
            } else {
                let id = number(&v["id"])?;
                let e = p
                    .experts
                    .iter_mut()
                    .find(|e| e.id == id)
                    .context("missing_expert")?;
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
        let data = [
            Sample {
                text: "apple".into(),
                label: "food".into(),
            },
            Sample {
                text: "train".into(),
                label: "transport".into(),
            },
        ];
        let result = apply(
            &mut p,
            ExpertCommand::Add,
            &json!({"config":config, "source":"csv", "kind":"hybrid", "name":" Expert "}),
            Some(&data),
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
