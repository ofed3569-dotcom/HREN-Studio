// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Evaluation is read-only. Rows never become training data or part of a project.
use crate::{
    graph::{Graph, Prediction},
    network::{Network, Sample, parse_training_csv},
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

#[derive(Default)]
struct Independence {
    unknown: bool,
    projected_overlap: usize,
}

impl Independence {
    fn attach(&self, value: &mut Value) {
        value["unknown"] = json!(self.unknown);
        value["projectedOverlap"] = json!(self.projected_overlap);
        value["independent"] = json!(!self.unknown && self.projected_overlap == 0);
    }
}

/// A flow can supply a larger object than a particular signal expert uses.
/// Identify the actual root-fed models and their selected inputs; intermediate
/// expert outputs aren't independent test cases in their own right.
fn root_projection(
    graph: &Graph,
    model: &Network,
    id: u32,
    text: &str,
) -> Result<Option<(String, bool)>> {
    let fields = if text.trim_start().starts_with('{') {
        Some(serde_json::from_str::<BTreeMap<String, Value>>(text).context("flow_input")?)
    } else {
        None
    };
    let root_text = fields
        .as_ref()
        .map_or(Some(text), |map| map.get("text").and_then(Value::as_str));
    let root = graph
        .nodes
        .iter()
        .find(|node| node.kind == "input")
        .context("terminals")?
        .id;
    let target = graph
        .nodes
        .iter()
        .find(|node| node.expert == Some(id))
        .context("missing_expert")?
        .id;
    let mut pending = vec![root];
    let mut seen = BTreeSet::new();
    let mut root_fed = false;
    while let Some(node_id) = pending.pop() {
        if !seen.insert(node_id) {
            continue;
        }
        if node_id == target {
            root_fed = true;
            break;
        }
        let node = graph
            .nodes
            .iter()
            .find(|node| node.id == node_id)
            .context("node")?;
        let port = match node.kind.as_str() {
            "input" => None,
            "router" => Some(u8::from(
                !root_text.context("flow_input")?.to_lowercase().contains(
                    &node
                        .keyword
                        .as_deref()
                        .context("keyword")?
                        .trim()
                        .to_lowercase(),
                ),
            )),
            "aggregate" if node.mode.as_deref() == Some("merge") => None,
            _ => continue,
        };
        pending.extend(
            graph
                .edges
                .iter()
                .filter(|edge| edge.from == node_id && port.is_none_or(|value| edge.port == value))
                .map(|edge| edge.to),
        );
    }
    if !root_fed {
        return Ok(None);
    }
    if !model.is_signal() {
        return Ok(root_text.map(|value| (value.to_owned(), true)));
    }
    let Some(fields) = fields else {
        return Ok(None);
    };
    let mut selected = BTreeMap::new();
    for name in model.input_names() {
        let Some(value) = fields.get(name) else {
            // A fan-in may also contain a downstream channel. The entire
            // actual model input is then determined during graph execution.
            return Ok(None);
        };
        selected.insert(name, value);
    }
    let full = selected.len() == fields.len();
    Ok(Some((serde_json::to_string(&selected)?, full)))
}

fn graph_independence(project: &Project, graph: &Graph, data: &[Sample]) -> Result<Independence> {
    let flow = graph.is_flow(&project.experts);
    let experts = project
        .experts
        .iter()
        .filter(|expert| {
            graph
                .nodes
                .iter()
                .any(|node| node.expert == Some(expert.id))
        })
        .map(|expert| Ok((expert, expert.known_exposure()?)))
        .collect::<Result<Vec<_>>>()?;
    let mut report = Independence {
        unknown: experts.iter().any(|(_, exposure)| !exposure.complete),
        ..Independence::default()
    };
    let mut equivalent = BTreeSet::new();
    let mut raw = BTreeSet::new();
    for row in data {
        let normalized = if flow && row.text.trim_start().starts_with('{') {
            serde_json::from_str::<Value>(&row.text)?.to_string()
        } else {
            normalize(&row.text)
        };
        ensure!(raw.insert(normalized), "eval_duplicate");
        let mut keys = Vec::new();
        let mut overlaps = 0;
        for (expert, exposure) in &experts {
            let projection = if flow {
                root_projection(graph, &expert.model, expert.id, &row.text)?
            } else {
                Some((row.text.clone(), true))
            };
            let Some((input, full)) = projection else {
                continue;
            };
            let key = expert.model.input_fingerprint(&input)?;
            keys.push((expert.id, key));
            if exposure.contains(key) {
                ensure!(!full, "eval_overlap");
                overlaps += 1;
            }
        }
        if !keys.is_empty() {
            ensure!(overlaps < keys.len(), "eval_overlap");
            ensure!(equivalent.insert(keys), "eval_duplicate");
        }
        report.projected_overlap += usize::from(overlaps > 0);
    }
    Ok(report)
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
    let mut unknown = false;
    let mut systems = vec![];
    let mut skipped = vec![];
    for (name, g) in graphs {
        let run = || -> Result<(Value, Independence, usize)> {
            let work = estimate(project, g, data.len())?;
            ensure!(work <= remaining, "eval_limit");
            let independence = graph_independence(project, g, data)?;
            let (summary, outputs) = flow_metrics(project, g, data, &Expected::Classes)?;
            ensure!(&outputs == labels, "incompatible");
            Ok((summary, independence, work))
        };
        match run() {
            Ok((mut summary, independence, work)) => {
                remaining -= work;
                unknown |= independence.unknown;
                independence.attach(&mut summary);
                summary["name"] = json!(name);
                systems.push(summary);
            }
            Err(_) if name.is_some() => skipped.push(name.unwrap().clone()),
            Err(error) => return Err(error),
        }
    }
    Ok(
        json!({"labels":labels,"systems":systems,"unknown":unknown,"skipped":1+project.variants.len()-systems.len(),"skippedNames":skipped}),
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
    let (mut value, labels) = result_metrics(data, expected, |row| {
        graph.run_with(&project.experts, &row.text, project.mixture.as_ref())
    })?;
    if matches!(expected, Expected::Classes) {
        let rows = project
            .experts
            .iter()
            .filter(|expert| {
                graph
                    .nodes
                    .iter()
                    .any(|node| node.expert == Some(expert.id))
                    && expert.model.labels == labels
            })
            .flat_map(|expert| &expert.data);
        value["baseline"] = class_baseline(&labels, rows, data);
    }
    Ok((value, labels))
}

fn class_baseline<'a>(
    labels: &[String],
    rows: impl Iterator<Item = &'a Sample>,
    test: &[Sample],
) -> Value {
    let mut counts = vec![0usize; labels.len()];
    for row in rows {
        if let Ok(index) = labels.binary_search(&row.label) {
            counts[index] += 1;
        }
    }
    if let Some((index, _)) = counts
        .iter()
        .enumerate()
        .max_by_key(|&(index, count)| (*count, std::cmp::Reverse(index)))
        .filter(|(_, count)| **count > 0)
    {
        let correct = test.iter().filter(|row| row.label == labels[index]).count();
        json!({"kind":"attachedMajority","label":labels[index],"accuracy":correct as f64/test.len() as f64})
    } else {
        json!({"kind":"uniform","accuracy":1.0/labels.len() as f64})
    }
}

fn token_edits(expected: &[&str], actual: &[&str]) -> usize {
    let mut previous: Vec<usize> = (0..=actual.len()).collect();
    let mut next = vec![0; previous.len()];
    for (i, expected) in expected.iter().enumerate() {
        next[0] = i + 1;
        for (j, actual) in actual.iter().enumerate() {
            next[j + 1] = (previous[j] + usize::from(expected != actual))
                .min(previous[j + 1] + 1)
                .min(next[j] + 1);
        }
        std::mem::swap(&mut previous, &mut next);
    }
    previous[actual.len()]
}

fn result_metrics(
    data: &[Sample],
    expected: &Expected,
    run: impl Fn(&Sample) -> Result<Prediction>,
) -> Result<(Value, Vec<String>)> {
    let start = std::time::Instant::now();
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
            let mut baseline_absolute = 0.0;
            let mut baseline_squared = 0.0;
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
                    let baseline_delta = f64::from(target[key]);
                    baseline_absolute += baseline_delta.abs();
                    baseline_squared += baseline_delta * baseline_delta;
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
                "rmse":(squared.iter().sum::<f64>()/count).sqrt(),"fields":fields,
                "baseline":{"kind":"zero","mae":baseline_absolute/count,"rmse":(baseline_squared/count).sqrt()}}),
                labels,
            )
        }
        Expected::Text => {
            let mut exact = 0;
            let mut edits = 0;
            let mut reference_tokens = 0;
            for row in data {
                let result = run(row)?.text.context("flow_eval")?;
                let expected: Vec<_> = row.label.split_whitespace().collect();
                let actual: Vec<_> = result.split_whitespace().collect();
                exact += usize::from(actual == expected);
                edits += token_edits(&expected, &actual);
                reference_tokens += expected.len();
            }
            (
                json!({"total":data.len(),"correct":exact,"accuracy":exact as f64/data.len() as f64,
                    "tokenEdits":edits,"referenceTokens":reference_tokens,"wordErrorRate":edits as f64/reference_tokens.max(1) as f64}),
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
            let mut cross_entropy = 0.0;
            let mut brier = 0.0;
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
                ensure!(
                    probabilities
                        .iter()
                        .all(|&score| (0.0..=1.0).contains(&score))
                        && (probabilities.iter().sum::<f32>() - 1.0).abs() < 0.001,
                    "no_result"
                );
                cross_entropy -= f64::from(probabilities[target]).max(1e-12).ln();
                brier += probabilities
                    .iter()
                    .enumerate()
                    .map(|(i, &score)| {
                        (f64::from(score) - f64::from(u8::from(i == target))).powi(2)
                    })
                    .sum::<f64>();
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
            result["crossEntropy"] = json!(cross_entropy / data.len() as f64);
            result["brier"] = json!(brier / data.len() as f64);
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
        let independence = match graph_independence(project, g, data) {
            Ok(report) => report,
            Err(_) if name.is_some() => {
                skipped.push(name.unwrap().clone());
                continue;
            }
            Err(error) => return Err(error),
        };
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
                unknown |= independence.unknown;
                independence.attach(&mut result);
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

fn expert_prediction(model: &Network, text: &str) -> Result<Prediction> {
    let mut result = Prediction {
        labels: vec![],
        probabilities: vec![],
        trace: vec![],
        total: model.params(),
        active: model.params(),
        elapsed_ms: 0.0,
        values: None,
        text: None,
        rounds: None,
    };
    if model.is_reply() {
        result.text = Some(model.generate(text, 64)?);
    } else {
        let output = model.predict(text)?;
        if model.is_regression() {
            result.values = Some(model.labels.iter().cloned().zip(output).collect());
        } else {
            result.labels = model.labels.clone();
            result.probabilities = output;
        }
    }
    Ok(result)
}

fn signal_baseline(
    training: &[Sample],
    expected: &[BTreeMap<String, f32>],
    labels: &[String],
) -> Result<Value> {
    let mut means = BTreeMap::new();
    for row in training {
        for (name, value) in targets(row)? {
            *means.entry(name).or_insert(0.0) += f64::from(value) / training.len() as f64;
        }
    }
    let mut mae = 0.0;
    let mut squared = 0.0;
    for row in expected {
        for name in labels {
            let delta = f64::from(row[name]) - means.get(name).copied().unwrap_or(0.0);
            mae += delta.abs();
            squared += delta * delta;
        }
    }
    let count = (expected.len() * labels.len()) as f64;
    Ok(json!({"kind":"attachedMean","mae":mae/count,"rmse":(squared/count).sqrt()}))
}

pub(super) fn compare_expert(project: &Project, id: u32, data: &[Sample]) -> Result<Value> {
    let expert = project.by_id(id)?;
    let model = &expert.model;
    ensure!(model.epochs > 0, "untrained");
    let task = if model.is_reply() {
        "reply"
    } else if model.is_regression() {
        "signal"
    } else {
        "class"
    };
    let limit = if model.is_signal() || model.is_reply() {
        FLOW_EVAL_ROWS
    } else {
        1000
    };
    ensure!((1..=limit).contains(&data.len()), "eval_limit");
    let expected = Expected::new(task, data)?;
    let passes = if model.is_reply() { 129 } else { 2 };
    ensure!(
        model
            .params()
            .saturating_mul(data.len())
            .saturating_mul(passes)
            <= EVAL_WORK,
        "eval_limit"
    );
    let exposure = expert.known_exposure()?;
    let mut held = BTreeSet::new();
    for row in data {
        let key = model.input_fingerprint(&row.text)?;
        ensure!(held.insert(key), "eval_duplicate");
        ensure!(!exposure.contains(key), "eval_overlap");
    }
    let independence = Independence {
        unknown: !exposure.complete,
        ..Independence::default()
    };
    let (mut value, labels) =
        result_metrics(data, &expected, |row| expert_prediction(model, &row.text))?;
    match expected {
        Expected::Signals(ref rows) if !expert.data.is_empty() => {
            value["baseline"] = signal_baseline(&expert.data, rows, &labels)?;
        }
        Expected::Classes => {
            value["baseline"] = class_baseline(&labels, expert.data.iter(), data);
        }
        Expected::Text => {
            let mut responses = BTreeMap::<String, usize>::new();
            for row in &expert.data {
                *responses
                    .entry(row.label.split_whitespace().collect::<Vec<_>>().join(" "))
                    .or_default() += 1;
            }
            if let Some((response, _)) = responses
                .into_iter()
                .max_by(|a, b| a.1.cmp(&b.1).then_with(|| b.0.cmp(&a.0)))
            {
                let correct = data
                    .iter()
                    .filter(|row| row.label.split_whitespace().eq(response.split_whitespace()))
                    .count();
                value["baseline"] = json!({"kind":"attachedMajorityResponse","accuracy":correct as f64/data.len() as f64});
            }
        }
        _ => {}
    }
    let known_targets = !model.is_reply()
        || data.iter().all(|row| {
            row.label.split_whitespace().all(|word| {
                model
                    .labels
                    .binary_search_by(|label| label.as_str().cmp(word))
                    .is_ok()
            })
        });
    if known_targets {
        // Frozen-weight assessment exposes the supervised objective. For a
        // reply expert its teacher-forced token metric is distinct from the
        // independently generated sequence accuracy above.
        let assessment = model.assess(data, &|| false)?;
        value["loss"] = json!(assessment.loss);
        value["assessmentRows"] = json!(assessment.rows);
        if model.is_reply() {
            value["teacherForcedAccuracy"] = json!(assessment.accuracy);
        }
    }
    if model.is_reply() {
        let mut known = 0;
        let mut total = 0;
        for token in data.iter().flat_map(|row| row.label.split_whitespace()) {
            known += usize::from(
                model
                    .labels
                    .binary_search_by(|label| label.as_str().cmp(token))
                    .is_ok(),
            );
            total += 1;
        }
        value["vocabularyCoverage"] = json!(known as f64 / total.max(1) as f64);
    }
    independence.attach(&mut value);
    value["name"] = Value::Null;
    let mut result = json!({"labels":labels,"systems":[value],"unknown":independence.unknown,"skipped":0,"skippedNames":[]});
    if task != "class" {
        result["task"] = json!(task);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        network::Config,
        project::{Expert, LearningState, Variant},
    };

    fn expert(id: u32, kind: &str, csv: &str) -> Result<Expert> {
        let data = parse_training_csv(csv, kind)?;
        let mut model = Network::new(kind, &data, 42 + u64::from(id))?;
        let config = Config {
            epochs: 1,
            batch: 2,
            rate: 0.01,
            optimizer: "adam".into(),
            accumulation: 1,
            checkpoint: 0,
        };
        model.train_epoch(&data, &config)?;
        let mut expert = Expert {
            id,
            name: format!("Expert {id}"),
            model,
            data,
            config,
            remaining: 0,
            learning: Some(LearningState::new("csv", 42 + u64::from(id), true)),
        };
        expert.record_current_training()?;
        Ok(expert)
    }

    #[test]
    fn historical_exposure_and_overlapping_variant_are_detected() -> Result<()> {
        let mut project = Project::new("Evaluation")?;
        let a = expert(1, "signal-classifier", "in:x,label\n-0.8,low\n0.8,high")?;
        let b = expert(2, "signal-classifier", "in:x,label\n-0.3,low\n0.3,high")?;
        let test = b.data.clone();
        project.experts = vec![a, b];
        let graph = Graph::parallel(&[1]);
        project.variants.push(Variant {
            name: "Seen".into(),
            graph: Graph::parallel(&[2]),
        });
        let score = compare_flow(&project, &graph, "class", &test)?;
        assert_eq!(score["systems"].as_array().unwrap().len(), 1);
        assert_eq!(score["skippedNames"], json!(["Seen"]));
        assert_eq!(score["systems"][0]["independent"], true);
        project.experts[0].record_training(&test)?;
        assert_eq!(
            compare_expert(&project, 1, &test).unwrap_err().to_string(),
            "eval_overlap"
        );
        assert_eq!(
            compare_flow(&project, &graph, "class", &test)
                .unwrap_err()
                .to_string(),
            "eval_overlap"
        );
        Ok(())
    }

    #[test]
    fn composed_root_projection_is_reported_without_claiming_independence() -> Result<()> {
        let mut project = Project::new("Signals")?;
        project.experts = vec![
            expert(1, "signal", "in:x,out:a\n-0.5,-0.5\n0.5,0.5")?,
            expert(2, "signal", "in:y,out:b\n-0.5,-0.5\n0.5,0.5")?,
        ];
        let mut graph = Graph::parallel(&[1, 2]);
        graph
            .nodes
            .iter_mut()
            .find(|node| node.kind == "aggregate")
            .unwrap()
            .mode = Some("merge".into());
        let test = parse_training_csv(
            "in:x,in:y,out:a,out:b\n0.5,0.25,0.5,0.25\n0.1,0.2,0.1,0.2",
            "signal",
        )?;
        let result = compare_flow(&project, &graph, "signal", &test)?;
        assert_eq!(result["systems"][0]["projectedOverlap"], 1);
        assert_eq!(result["systems"][0]["independent"], false);
        let test = parse_training_csv("in:x,in:y,out:a\n0.5,0.25,0.5", "signal")?;
        assert_eq!(
            compare_flow(&project, &Graph::parallel(&[1]), "signal", &test)
                .unwrap_err()
                .to_string(),
            "eval_overlap"
        );
        Ok(())
    }

    #[test]
    fn standalone_metrics_use_unseen_inputs_and_report_baseline() -> Result<()> {
        let mut project = Project::new("Signals")?;
        project
            .experts
            .push(expert(1, "signal", "in:x,out:y\n-0.5,-0.5\n0.5,0.5")?);
        let rows = parse_training_csv("in:x,out:y\n-0.2,-0.2\n0.3,0.3", "signal")?;
        let result = compare_expert(&project, 1, &rows)?;
        assert_eq!(result["systems"][0]["baseline"]["kind"], "attachedMean");
        assert!(result["systems"][0]["loss"].as_f64().unwrap() >= 0.0);
        assert_eq!(token_edits(&["a", "b", "c"], &["a", "c", "d"]), 2);
        Ok(())
    }

    #[test]
    fn metrics_keep_true_and_predicted_axes_separate() {
        let s = scores(&[vec![1, 1], vec![0, 2]]);
        assert_eq!(s["accuracy"], 0.75);
        assert_eq!(s["classes"][0]["precision"], 1.);
        assert_eq!(s["classes"][0]["recall"], 0.5);
        assert!((s["macroF1"].as_f64().unwrap() - (2. / 3. + 0.8) / 2.).abs() < 1e-10);
    }
}
