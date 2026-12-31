// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Evaluation is read-only. Rows never become training data or part of a project.
use crate::{
    graph::{Graph, Prediction},
    network::{Sample, parse_training_csv},
    project::Project,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub(super) const EXAMPLES: &str = include_str!("../../assets/helpdesk-test.csv");

fn normalize(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_lowercase()
}

fn scores(rows: &[Vec<usize>]) -> Value {
    let n = rows.len();
    let mut correct = 0;
    let mut total = 0;
    let mut macro_f1 = 0.0;
    let mut classes = vec![];
    for (i, row) in rows.iter().enumerate() {
        let tp = row[i];
        let support: usize = row.iter().sum();
        let predicted: usize = rows.iter().map(|r| r[i]).sum();
        total += support;
        correct += tp;
        let precision = tp as f64 / predicted.max(1) as f64;
        let recall = tp as f64 / support.max(1) as f64;
        let f1 = (2 * tp) as f64 / (support + predicted).max(1) as f64;
        macro_f1 += f1;
        classes.push(json!({"precision":precision,"recall":recall,"f1":f1,"n":support}));
    }
    json!({"correct":correct,"total":total,"accuracy":correct as f64 / total as f64,
        "macroF1":macro_f1/n as f64,"matrix":rows,"classes":classes})
}

pub(super) fn compare(project: &Project, current: &Graph, data: &[Sample]) -> Result<Value> {
    ensure!((1..=1000).contains(&data.len()), "eval_limit");
    let experts = &project.experts;
    let mixture = project.mixture.as_ref();
    current.validate_with(experts, mixture)?;
    let id = current
        .nodes
        .iter()
        .find_map(|n| n.expert)
        .context("no_expert")?;
    let labels = &project.by_id(id)?.model.labels;
    let mut graphs = vec![(None, current)];
    for variant in &project.variants {
        let id = variant
            .graph
            .nodes
            .iter()
            .find_map(|n| n.expert)
            .context("no_expert")?;
        if !variant.graph.is_flow(experts) && project.by_id(id)?.model.labels == *labels {
            graphs.push((Some(&variant.name), &variant.graph));
        }
    }
    let mut remaining = EVAL_WORK;
    let mut eligible = Vec::new();
    for (name, graph) in graphs {
        let work = estimate(project, graph, data.len())?;
        if work > remaining {
            ensure!(name.is_some(), "eval_limit");
            continue;
        }
        remaining -= work;
        eligible.push((name, graph));
    }
    let graphs = eligible;
    let mut held = BTreeSet::new();
    let mut targets = Vec::new();
    for row in data {
        let target = labels
            .binary_search(&row.label)
            .map_err(|_| anyhow::anyhow!("incompatible"))?;
        ensure!(held.insert(normalize(&row.text)), "eval_duplicate");
        targets.push(target);
    }
    ensure!(
        targets.iter().copied().collect::<BTreeSet<_>>().len() == labels.len(),
        "eval_missing"
    );
    let mut unknown = false;
    for expert in experts.iter().filter(|e| {
        graphs
            .iter()
            .any(|(_, g)| g.nodes.iter().any(|n| n.expert == Some(e.id)))
    }) {
        unknown |= expert.data.is_empty();
        for row in &expert.data {
            ensure!(!held.contains(&normalize(&row.text)), "eval_overlap");
        }
    }
    let mut systems = vec![];
    for (name, g) in graphs {
        let start = std::time::Instant::now();
        let mut rows = vec![vec![0; labels.len()]; labels.len()];
        let mut ties = 0;
        for (row, &expected) in data.iter().zip(&targets) {
            let prediction = g.run_with(experts, &row.text, mixture)?;
            let p = &prediction.probabilities;
            let max = p.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            // Label order is stable. A tie is assigned to the first label and counted separately.
            let chosen = p.iter().position(|v| *v == max).context("no_result")?;
            if p[chosen + 1..].contains(&max) {
                ties += 1;
            }
            rows[expected][chosen] += 1;
        }
        let mut summary = scores(&rows);
        summary["name"] = json!(name);
        summary["ties"] = json!(ties);
        summary["elapsed_ms"] = json!(start.elapsed().as_secs_f64() * 1000.);
        systems.push(summary);
    }
    Ok(
        json!({"labels":labels,"systems":systems,"unknown":unknown,"skipped":1+project.variants.len()-systems.len()}),
    )
}

/// Graph-level tasks use their own output contract. CSV headers identify the
/// kind of independent test (named numeric targets, text responses, or classes).
pub(super) fn read_flow(text: &str) -> Result<(&'static str, Vec<Sample>)> {
    for (task, kind) in [
        ("signal", "signal"),
        ("reply", "reply"),
        ("class", "signal-classifier"),
        ("class", "hybrid"),
    ] {
        if let Ok(rows) = parse_training_csv(text, kind) {
            return Ok((task, rows));
        }
    }
    anyhow::bail!("csv")
}

const FLOW_EVAL_ROWS: usize = 256;
// Bound total evaluation work across variants, including larger trainable
// architectures and the configured maximum reply length of each flow.
const EVAL_WORK: usize = 4_000_000_000;

fn estimate(project: &Project, graph: &Graph, rows: usize) -> Result<usize> {
    let work = if graph.is_flow(&project.experts) {
        graph.flow_work_estimate(&project.experts)?
    } else {
        let experts: u64 = graph
            .nodes
            .iter()
            .filter_map(|n| n.expert)
            .filter_map(|id| project.by_id(id).ok())
            .map(|e| e.model.params() as u64)
            .sum();
        let gate = if graph.uses_gate() {
            project
                .mixture
                .as_ref()
                .map_or(0, |mixture| mixture.gate.params() as u64)
        } else {
            0
        };
        experts.saturating_add(gate)
    };
    Ok(usize::try_from(work)
        .unwrap_or(usize::MAX)
        .saturating_mul(rows))
}

fn targets(row: &Sample) -> Result<BTreeMap<String, f32>> {
    serde_json::from_str::<BTreeMap<String, f32>>(&row.label).context("flow_eval")
}

enum Expected {
    Signals(Vec<BTreeMap<String, f32>>),
    Text,
    Classes,
}

impl Expected {
    fn new(task: &str, data: &[Sample]) -> Result<Self> {
        Ok(match task {
            "signal" => Self::Signals(data.iter().map(targets).collect::<Result<Vec<_>>>()?),
            "reply" => Self::Text,
            "class" => Self::Classes,
            _ => anyhow::bail!("flow_eval"),
        })
    }

    fn task(&self) -> &'static str {
        match self {
            Self::Signals(_) => "signal",
            Self::Text => "reply",
            Self::Classes => "class",
        }
    }
}

/// Evaluate one graph, preserving the type and names of every expected result.
fn flow_metrics(
    project: &Project,
    graph: &Graph,
    data: &[Sample],
    expected: &Expected,
) -> Result<(Value, Vec<String>)> {
    graph.validate_with(&project.experts, project.mixture.as_ref())?;
    let start = std::time::Instant::now();
    let run = |row: &Sample| graph.run_with(&project.experts, &row.text, project.mixture.as_ref());
    let (mut value, labels) = match expected {
        Expected::Signals(expected) => {
            let labels: Vec<_> = expected
                .first()
                .context("flow_eval")?
                .keys()
                .cloned()
                .collect();
            ensure!(
                !labels.is_empty()
                    && expected
                        .iter()
                        .all(|target| target.keys().eq(labels.iter())),
                "flow_eval"
            );
            let mut absolute = vec![0.0f64; labels.len()];
            let mut squared = vec![0.0f64; labels.len()];
            for (row, target) in data.iter().zip(expected) {
                let prediction = run(row)?;
                ensure!(prediction.probabilities.is_empty(), "flow_eval");
                let fields = prediction.values.context("flow_eval")?;
                ensure!(fields.keys().eq(labels.iter()), "flow_eval");
                for (i, key) in labels.iter().enumerate() {
                    let delta = f64::from(fields[key]) - f64::from(target[key]);
                    ensure!(delta.is_finite(), "no_result");
                    absolute[i] += delta.abs();
                    squared[i] += delta * delta;
                }
            }
            let n = data.len() as f64;
            let fields = labels
                .iter()
                .enumerate()
                .map(|(i, name)| {
                    json!({
                        "name":name, "mae":absolute[i]/n, "rmse":(squared[i]/n).sqrt()
                    })
                })
                .collect::<Vec<_>>();
            let count = n * labels.len() as f64;
            (
                json!({"total":data.len(),"mae":absolute.iter().sum::<f64>()/count,
                "rmse":(squared.iter().sum::<f64>()/count).sqrt(),"fields":fields}),
                labels,
            )
        }
        Expected::Text => {
            let mut exact = 0;
            for row in data {
                let result = run(row)?.text.context("flow_eval")?;
                exact += usize::from(result.split_whitespace().eq(row.label.split_whitespace()));
            }
            (
                json!({"total":data.len(),"correct":exact,"accuracy":exact as f64/data.len() as f64}),
                vec![],
            )
        }
        Expected::Classes => {
            // The final expert defines the label space, not the first expert.
            let mut first = Some(run(&data[0])?);
            let labels = first.as_ref().unwrap().labels.clone();
            ensure!(labels.len() >= 2, "flow_eval");
            let mut matrix = vec![vec![0usize; labels.len()]; labels.len()];
            let mut seen = BTreeSet::new();
            let mut ties = 0;
            for row in data {
                let Prediction {
                    labels: actual,
                    probabilities,
                    ..
                } = if let Some(prediction) = first.take() {
                    prediction
                } else {
                    run(row)?
                };
                ensure!(
                    labels == actual && probabilities.len() == labels.len(),
                    "flow_eval"
                );
                let target = labels
                    .binary_search(&row.label)
                    .map_err(|_| anyhow::anyhow!("incompatible"))?;
                seen.insert(target);
                let max = probabilities
                    .iter()
                    .copied()
                    .fold(f32::NEG_INFINITY, f32::max);
                let chosen = probabilities
                    .iter()
                    .position(|v| *v == max)
                    .context("no_result")?;
                ties += usize::from(probabilities[chosen + 1..].contains(&max));
                matrix[target][chosen] += 1;
            }
            ensure!(seen.len() == labels.len(), "eval_missing");
            let mut result = scores(&matrix);
            result["ties"] = json!(ties);
            (result, labels)
        }
    };
    value["elapsed_ms"] = json!(start.elapsed().as_secs_f64() * 1000.);
    Ok((value, labels))
}

pub(super) fn compare_flow(
    project: &Project,
    current: &Graph,
    task: &str,
    data: &[Sample],
) -> Result<Value> {
    ensure!((1..=FLOW_EVAL_ROWS).contains(&data.len()), "eval_limit");
    let expected = Expected::new(task, data)?;
    let norm = |text: &str| {
        if text.trim_start().starts_with('{')
            && let Ok(Value::Object(fields)) = serde_json::from_str::<Value>(text)
        {
            Value::Object(fields).to_string()
        } else {
            normalize(text)
        }
    };
    let mut held = BTreeSet::new();
    for row in data {
        ensure!(held.insert(norm(&row.text)), "eval_duplicate");
    }

    let mut graphs = vec![(None, current)];
    for variant in &project.variants {
        graphs.push((Some(&variant.name), &variant.graph));
    }
    let mut remaining = EVAL_WORK;
    let mut unknown = false;
    let mut systems = vec![];
    let mut labels = vec![];
    let mut skipped = vec![];
    for (name, g) in graphs {
        // Test a variant only when its work fits the request budget and
        // all of its external inputs/outputs match this test dataset.
        let work = match estimate(project, g, data.len()) {
            Ok(work) => work,
            Err(error) => {
                if let Some(name) = name {
                    skipped.push(name.clone());
                    continue;
                }
                return Err(error);
            }
        };
        if work > remaining {
            if let Some(name) = name {
                skipped.push(name.clone());
                continue;
            }
            anyhow::bail!("eval_limit");
        }
        if let Some(name) = name
            && !g.is_flow(&project.experts)
            && !matches!(expected, Expected::Classes)
        {
            skipped.push(name.clone());
            continue;
        }
        let mut overlap = false;
        for expert in project
            .experts
            .iter()
            .filter(|e| g.nodes.iter().any(|n| n.expert == Some(e.id)))
        {
            unknown |= expert.data.is_empty();
            if expert
                .data
                .iter()
                .any(|row| held.contains(&norm(&row.text)))
            {
                overlap = true;
            }
        }
        if overlap {
            if let Some(name) = name {
                skipped.push(name.clone());
                continue;
            }
            anyhow::bail!("eval_overlap");
        }
        remaining -= work;
        match flow_metrics(project, g, data, &expected) {
            Ok((mut result, outputs)) => {
                if name.is_none() {
                    labels = outputs;
                } else if let Some(name) = name
                    && outputs != labels
                {
                    skipped.push(name.clone());
                    continue;
                }
                result["name"] = json!(name);
                systems.push(result);
            }
            Err(_) if name.is_some() => skipped.push(name.unwrap().clone()),
            Err(error) => return Err(error),
        }
    }
    let mut value = json!({"labels":labels,"systems":systems,"unknown":unknown,
        "skipped":skipped.len(),"skippedNames":skipped});
    if expected.task() != "class" {
        value["task"] = json!(expected.task());
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn metrics_keep_true_and_predicted_axes_separate() {
        let s = scores(&[vec![1, 1], vec![0, 2]]);
        assert_eq!(s["accuracy"], 0.75);
        assert_eq!(s["classes"][0]["precision"], 1.);
        assert_eq!(s["classes"][0]["recall"], 0.5);
        assert!((s["macroF1"].as_f64().unwrap() - (2. / 3. + 0.8) / 2.).abs() < 1e-10);
    }
}
