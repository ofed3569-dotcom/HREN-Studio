// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Legacy probability graphs and bounded typed flows.
use crate::project::{Expert, Mixture};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

mod flow;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rounds: Option<u8>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reply_tokens: Option<u8>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Node {
    pub id: u32,
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expert: Option<u32>,
    pub x: f32,
    pub y: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub keyword: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct Edge {
    pub from: u32,
    pub to: u32,
    #[serde(default)]
    pub port: u8,
}

#[derive(Serialize, Debug)]
pub struct Step {
    pub id: u32,
    pub expert: Option<u32>,
    pub kind: String,
    pub mode: Option<String>,
    pub probabilities: Vec<f32>,
    pub raw: Vec<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub weight: Option<f32>,
    pub port: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub values: Option<BTreeMap<String, f32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text_truncated: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub round: Option<u8>,
}
#[derive(Serialize, Debug)]
pub struct Prediction {
    pub labels: Vec<String>,
    pub probabilities: Vec<f32>,
    pub trace: Vec<Step>,
    pub total: usize,
    pub active: usize,
    pub elapsed_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub values: Option<BTreeMap<String, f32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rounds: Option<u8>,
}

fn combine(rows: &[&[f32]], vote: bool) -> Vec<f32> {
    let mut scores = vec![0.0; rows[0].len()];
    for row in rows {
        if vote {
            // A tied expert splits its vote among all maxima.
            let m = row.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let count = row.iter().filter(|&&v| v == m).count() as f32;
            for (s, &v) in scores.iter_mut().zip(*row) {
                if v == m {
                    *s += 1.0 / count;
                }
            }
        } else {
            for (s, v) in scores.iter_mut().zip(*row) {
                *s += v;
            }
        }
    }
    for s in &mut scores {
        *s /= rows.len() as f32;
    }
    scores
}

impl Graph {
    /// Drafts can contain open ports but must be safe to display and serialize.
    pub fn check_draft(&self, experts: &[Expert]) -> Result<()> {
        ensure!(
            self.nodes.len() <= 96 && self.edges.len() <= 256,
            "graph_limit"
        );
        ensure!(
            self.rounds.is_none_or(|n| (1..=16).contains(&n)),
            "flow_rounds"
        );
        ensure!(
            self.reply_tokens.is_none_or(|n| (1..=64).contains(&n)),
            "flow_tokens"
        );
        let mut ids = BTreeSet::new();
        let mut used = BTreeSet::new();
        for n in &self.nodes {
            ensure!(
                n.id > 0 && ids.insert(n.id) && n.x.abs() <= 100000.0 && n.y.abs() <= 100000.0,
                "node"
            );
            ensure!(
                matches!(
                    n.kind.as_str(),
                    "input" | "expert" | "router" | "aggregate" | "output" | "memory"
                ),
                "node"
            );
            if n.kind == "expert" {
                ensure!(
                    experts.iter().any(|e| Some(e.id) == n.expert) && used.insert(n.expert),
                    "missing_expert"
                );
            } else {
                ensure!(n.expert.is_none(), "node");
            }
            ensure!(
                n.keyword
                    .as_ref()
                    .is_none_or(|s| n.kind == "router" && s.len() <= 512)
                    && n.mode.as_deref().is_none_or(|s| n.kind == "aggregate"
                        && matches!(s, "vote" | "mean" | "mixture" | "merge")),
                "node"
            );
        }
        let mut seen = BTreeSet::new();
        for e in &self.edges {
            ensure!(
                ids.contains(&e.from)
                    && ids.contains(&e.to)
                    && e.from != e.to
                    && e.port <= 1
                    && seen.insert((e.from, e.to, e.port)),
                "edge"
            );
        }
        Ok(())
    }

    fn order(&self, experts: &[Expert]) -> Result<Vec<&Node>> {
        self.check_draft(experts)?;
        for role in ["input", "output"] {
            ensure!(
                self.nodes.iter().filter(|n| n.kind == role).count() == 1,
                "terminals"
            );
        }
        let nodes: BTreeMap<_, _> = self.nodes.iter().map(|n| (n.id, n)).collect();
        let mut degrees = BTreeMap::new();
        let mut queue = VecDeque::new();
        let mut labels = None;
        for n in &self.nodes {
            let ins = self.edges.iter().filter(|e| e.to == n.id).count();
            let outs: Vec<_> = self.edges.iter().filter(|e| e.from == n.id).collect();
            for e in &outs {
                let to = &nodes[&e.to].kind;
                let valid = match n.kind.as_str() {
                    "input" | "router" => matches!(to.as_str(), "expert" | "router"),
                    "expert" | "aggregate" => {
                        matches!(to.as_str(), "expert" | "aggregate" | "output")
                    }
                    _ => false,
                };
                ensure!(valid && (n.kind == "router" || e.port == 0), "ports");
            }
            ensure!(n.kind == "output" || !outs.is_empty(), "dangling");
            match n.kind.as_str() {
                "input" => {
                    ensure!(ins == 0, "ports");
                    queue.push_back(n);
                }
                "aggregate" => ensure!(ins >= 2, "aggregate"),
                "router" => {
                    ensure!(
                        n.keyword.as_ref().is_some_and(|s| !s.trim().is_empty()),
                        "keyword"
                    );
                    ensure!(
                        ins == 1 && outs.len() == 2 && outs[0].port != outs[1].port,
                        "route"
                    );
                }
                "expert" => {
                    ensure!(ins == 1, "one_input");
                    let model = &experts
                        .iter()
                        .find(|e| Some(e.id) == n.expert)
                        .unwrap()
                        .model;
                    ensure!(model.epochs > 0, "untrained");
                    ensure!(labels.is_none_or(|l| l == &model.labels), "incompatible");
                    labels = Some(&model.labels);
                }
                _ => ensure!(ins == 1, "one_input"),
            }
            degrees.insert(n.id, ins);
        }
        let mut order = Vec::new();
        while let Some(n) = queue.pop_front() {
            order.push(n);
            for e in self.edges.iter().filter(|e| e.from == n.id) {
                let count = degrees.get_mut(&e.to).unwrap();
                *count -= 1;
                if *count == 0 {
                    queue.push_back(nodes[&e.to]);
                }
            }
        }
        ensure!(order.len() == self.nodes.len(), "cycle");
        ensure!(labels.is_some(), "no_expert");
        Ok(order)
    }

    /// A dense gate is only defined on a single flat parallel ensemble.
    pub fn parallel_members(&self, experts: &[Expert]) -> Result<Vec<u32>> {
        ensure!(!self.is_flow(experts), "flow_mixture");
        self.order(experts)?;
        let mut ids: Vec<_> = self.nodes.iter().filter_map(|n| n.expert).collect();
        ids.sort_unstable();
        ensure!(
            (2..=8).contains(&ids.len()) && self.nodes.len() == ids.len() + 3,
            "mixture_shape"
        );
        let agg = self
            .nodes
            .iter()
            .find(|n| n.kind == "aggregate")
            .context("mixture_shape")?;
        let source = self
            .nodes
            .iter()
            .find(|n| n.kind == "input")
            .context("terminals")?;
        let edge = |a, b| self.edges.iter().any(|e| e.from == a && e.to == b);
        ensure!(
            self.nodes
                .iter()
                .filter(|n| n.expert.is_some())
                .all(|n| edge(source.id, n.id) && edge(n.id, agg.id))
                && self.edges.len() == 2 * ids.len() + 1,
            "mixture_shape"
        );
        Ok(ids)
    }

    pub fn uses_gate(&self) -> bool {
        self.nodes
            .iter()
            .any(|n| n.mode.as_deref() == Some("mixture"))
    }

    pub fn is_flow(&self, experts: &[Expert]) -> bool {
        self.rounds.is_some()
            || self.nodes.iter().any(|n| {
                n.kind == "memory"
                    || n.mode.as_deref() == Some("merge")
                    || n.expert.is_some_and(|id| {
                        experts
                            .iter()
                            .any(|e| e.id == id && (e.model.is_signal() || e.model.is_reply()))
                    })
            })
    }

    /// Conservative upper bound on model work for a typed flow request.
    pub fn flow_work_estimate(&self, experts: &[Expert]) -> Result<u64> {
        flow::work_estimate(self, experts)
    }

    pub fn validate_with(&self, experts: &[Expert], mixture: Option<&Mixture>) -> Result<()> {
        if self.is_flow(experts) {
            flow::validate(self, experts)?;
        } else if self.uses_gate() {
            let ids = self.parallel_members(experts)?;
            ensure!(mixture.is_some_and(|m| m.experts == ids), "mixture_missing");
        } else {
            self.order(experts)?;
        }
        Ok(())
    }

    pub fn validate(&self, experts: &[Expert]) -> Result<()> {
        self.validate_with(experts, None)
    }

    pub fn run(&self, experts: &[Expert], text: &str) -> Result<Prediction> {
        self.run_with(experts, text, None)
    }

    pub fn run_with(
        &self,
        experts: &[Expert],
        text: &str,
        mixture: Option<&Mixture>,
    ) -> Result<Prediction> {
        if self.is_flow(experts) {
            return flow::run(self, experts, text);
        }
        let start = std::time::Instant::now();
        ensure!(!text.trim().is_empty() && text.len() <= 16384, "input");
        let order = self.order(experts)?;
        let mut trace: Vec<Step> = vec![];
        let mut coefficients = BTreeMap::new();
        let mut gate_params = 0;
        if self.uses_gate() {
            self.validate_with(experts, mixture)?;
            let m = mixture.context("mixture_missing")?;
            let weights = m.gate.predict(text).context("mixture_missing")?;
            ensure!(weights.len() == m.experts.len(), "mixture_missing");
            coefficients.extend(m.experts.iter().copied().zip(weights));
            gate_params = m.gate.params();
        }
        let mut active = gate_params;
        let mut labels = vec![];
        let total = experts
            .iter()
            .filter(|e| self.nodes.iter().any(|n| n.expert == Some(e.id)))
            .map(|e| e.model.params())
            .sum::<usize>()
            + gate_params;
        for n in order {
            let inputs: Vec<&[f32]> = self
                .edges
                .iter()
                .filter(|e| e.to == n.id)
                .filter_map(|e| {
                    trace
                        .iter()
                        .find(|s| s.id == e.from && s.port.is_none_or(|p| e.port == p))
                })
                .map(|s| s.probabilities.as_slice())
                .collect();
            if n.kind != "input" && inputs.is_empty() {
                continue;
            }
            let mut step = Step {
                id: n.id,
                kind: n.kind.clone(),
                expert: n.expert,
                mode: n.mode.clone(),
                probabilities: vec![],
                raw: vec![],
                weight: n.expert.and_then(|id| coefficients.get(&id).copied()),
                port: None,
                values: None,
                text: None,
                text_truncated: None,
                round: None,
            };
            match n.kind.as_str() {
                "router" => {
                    step.port =
                        Some(u8::from(!text.to_lowercase().contains(
                            &n.keyword.as_ref().unwrap().trim().to_lowercase(),
                        )))
                }
                "expert" => {
                    let model = &experts
                        .iter()
                        .find(|e| Some(e.id) == n.expert)
                        .unwrap()
                        .model;
                    if labels.is_empty() {
                        labels = model.labels.clone();
                    }
                    active += model.params();
                    step.raw = model.predict(text)?;
                    step.probabilities = if inputs[0].is_empty() {
                        step.raw.clone()
                    } else {
                        step.mode = Some("refine".into());
                        combine(&[inputs[0], &step.raw], false)
                    };
                }
                "aggregate" if n.mode.as_deref() == Some("mixture") => {
                    let mut weighted = vec![0.0; labels.len()];
                    for s in trace.iter().filter(|s| s.expert.is_some()) {
                        let weight = s.weight.context("mixture_missing")?;
                        for (out, score) in weighted.iter_mut().zip(&s.raw) {
                            *out += weight * score;
                        }
                    }
                    step.probabilities = weighted;
                }
                "aggregate" => {
                    step.probabilities = combine(&inputs, n.mode.as_deref() == Some("vote"))
                }
                "output" => step.probabilities = inputs[0].to_vec(),
                _ => {}
            }
            trace.push(step);
        }
        let probabilities = trace
            .last()
            .filter(|s| s.kind == "output")
            .map(|s| s.probabilities.clone())
            .unwrap_or_default();
        ensure!(
            !probabilities.is_empty()
                && probabilities.iter().all(|v| v.is_finite())
                && (probabilities.iter().sum::<f32>() - 1.0).abs() < 0.001,
            "no_result"
        );
        Ok(Prediction {
            labels,
            probabilities,
            trace,
            total,
            active,
            elapsed_ms: start.elapsed().as_secs_f64() * 1000.0,
            values: None,
            text: None,
            rounds: None,
        })
    }

    pub fn parallel(ids: &[u32]) -> Self {
        if ids.is_empty() {
            return Self::default();
        }
        let mut g = Self::default();
        let mid = (ids.len() - 1) as f32 * 72.5;
        let node = |id, kind: &str, x, y, expert| Node {
            id,
            kind: kind.into(),
            x,
            y,
            expert,
            mode: if kind == "aggregate" {
                Some("mean".into())
            } else {
                None
            },
            keyword: None,
        };
        g.nodes.push(node(1, "input", 0., mid, None));
        let next = ids.len() as u32 + 2;
        for (i, &id) in ids.iter().enumerate() {
            let nid = i as u32 + 2;
            g.nodes
                .push(node(nid, "expert", 240., i as f32 * 145., Some(id)));
            g.edges.push(Edge {
                from: 1,
                to: nid,
                port: 0,
            });
            g.edges.push(Edge {
                from: nid,
                to: next,
                port: 0,
            });
        }
        if ids.len() > 1 {
            g.nodes.push(node(next, "aggregate", 480., mid, None));
            g.edges.push(Edge {
                from: next,
                to: next + 1,
                port: 0,
            });
            g.nodes.push(node(next + 1, "output", 720., mid, None));
        } else {
            g.nodes.push(node(next, "output", 480., mid, None));
        }
        g
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn distinct_aggregation_rules() {
        let a: [&[f32]; 3] = [&[0.51, 0.49], &[0.6, 0.4], &[0.01, 0.99]];
        assert!((combine(&a, false)[0] - 1.12 / 3.).abs() < 1e-6);
        assert_eq!(combine(&a, true), vec![2. / 3., 1. / 3.]);
        assert_eq!(combine(&[&[0.5, 0.5]], true), vec![0.5, 0.5]);
    }
}
