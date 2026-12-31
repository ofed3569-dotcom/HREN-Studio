// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Evaluation is read-only. Rows never become training data or part of a project.
use crate::{graph::Graph, network::Sample, project::Project};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::collections::BTreeSet;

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
        if project.by_id(id)?.model.labels == *labels {
            graphs.push((Some(&variant.name), &variant.graph));
        }
    }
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
