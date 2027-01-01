// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Named signal and text channels. Memories are read from a previous-round snapshot.
use super::{Edge, Graph, Node, Prediction, Step, combine};
use crate::{network::Network, project::Expert};
use anyhow::{Context, Result, ensure};
use serde::{
    Deserialize, Deserializer,
    de::{MapAccess, Visitor},
};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    fmt,
};

const MAX_CHANNELS: usize = 256;
const MAX_TEXT: usize = 16384;
const REPLY_TOKENS: usize = 64;
// Account for the actual selected architecture and response limit. Large
// networks remain bounded, while one maximum-size expert can execute a full
// 64-token response instead of being rejected by the former small-model cap.
const MAX_WORK: u64 = 4_000_000_000;
const MAX_TRACE_BYTES: usize = 8 * 1024 * 1024;
const TRACE_TEXT_BYTES: usize = 1024;

fn channel_name(name: &str, max_len: usize) -> bool {
    !name.is_empty()
        && name.len() <= max_len
        && name.trim() == name
        && name != "text"
        && !name.chars().any(char::is_control)
}

#[derive(Clone, Debug, Default)]
struct Shape {
    names: BTreeSet<String>,
    text: bool,
    dynamic: bool,
    categories: Option<Vec<String>>,
}

impl Shape {
    fn model(model: &Network) -> Result<Self> {
        if model.is_reply() {
            return Ok(Self {
                text: true,
                ..Self::default()
            });
        }
        let names = model.labels.iter().cloned().collect::<BTreeSet<_>>();
        ensure!(
            names.len() == model.labels.len()
                && !names.is_empty()
                && names.iter().all(|n| channel_name(n, 128)),
            "flow_channel"
        );
        ensure!(names.len() <= MAX_CHANNELS, "flow_limit");
        Ok(Self {
            names,
            categories: (!model.is_regression()).then(|| model.labels.clone()),
            ..Self::default()
        })
    }

    fn require_text(&self) -> Result<()> {
        ensure!(self.text || self.dynamic, "flow_text");
        Ok(())
    }

    fn require_inputs(&self, names: &[String]) -> Result<()> {
        ensure!(
            self.dynamic || names.iter().all(|name| self.names.contains(name)),
            "flow_missing_signal"
        );
        Ok(())
    }

    fn union(inputs: &[&Self]) -> Result<Self> {
        if inputs.len() == 1 {
            return Ok(inputs[0].clone());
        }
        let mut output = Self::default();
        for input in inputs {
            ensure!(!output.text || !input.text, "flow_duplicate");
            output.text |= input.text;
            output.dynamic |= input.dynamic;
            for name in &input.names {
                ensure!(output.names.insert(name.clone()), "flow_duplicate");
            }
        }
        ensure!(output.names.len() <= MAX_CHANNELS, "flow_limit");
        Ok(output)
    }

    fn average(inputs: &[&Self], vote: bool) -> Result<Self> {
        let first = inputs[0];
        ensure!(
            !first.names.is_empty()
                && !first.text
                && !first.dynamic
                && (!vote || first.categories.is_some()),
            "flow_aggregate"
        );
        ensure!(
            inputs.iter().all(|shape| !shape.text
                && !shape.dynamic
                && shape.names == first.names
                && shape.categories == first.categories),
            "flow_aggregate"
        );
        Ok(first.clone())
    }
}

#[derive(Clone, Debug, Default)]
struct Frame {
    values: BTreeMap<String, f32>,
    text: Option<String>,
    categories: Option<Vec<String>>,
}

// Collect the original entries instead of parsing into a JSON map that silently
// overwrites duplicate channel names.
struct ObjectEntries(Vec<(String, Value)>);

impl<'de> Deserialize<'de> for ObjectEntries {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        struct ObjectVisitor;
        impl<'de> Visitor<'de> for ObjectVisitor {
            type Value = ObjectEntries;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str("an object of named input channels")
            }
            fn visit_map<A: MapAccess<'de>>(
                self,
                mut access: A,
            ) -> std::result::Result<Self::Value, A::Error> {
                let mut entries = vec![];
                while let Some(entry) = access.next_entry()? {
                    entries.push(entry);
                }
                Ok(ObjectEntries(entries))
            }
        }
        deserializer.deserialize_map(ObjectVisitor)
    }
}

impl Frame {
    fn input(text: &str) -> Result<Self> {
        ensure!(
            !text.trim().is_empty() && text.len() <= MAX_TEXT,
            "flow_input"
        );
        if !text.trim_start().starts_with('{') {
            return Ok(Self {
                text: Some(text.to_owned()),
                ..Self::default()
            });
        }
        let entries = serde_json::from_str::<ObjectEntries>(text)
            .context("flow_input")?
            .0;
        let mut frame = Self::default();
        for (name, value) in entries {
            if name == "text" {
                ensure!(frame.text.is_none(), "flow_duplicate");
                let text = value.as_str().context("flow_input")?;
                ensure!(
                    !text.trim().is_empty() && text.len() <= MAX_TEXT,
                    "flow_input"
                );
                frame.text = Some(text.to_owned());
            } else {
                ensure!(channel_name(&name, 64), "flow_channel");
                let number = value.as_f64().context("flow_input")?;
                ensure!((-1.0..=1.0).contains(&number), "flow_input");
                ensure!(
                    frame.values.insert(name, number as f32).is_none(),
                    "flow_duplicate"
                );
            }
        }
        ensure!(frame.values.len() <= MAX_CHANNELS, "flow_limit");
        ensure!(
            frame.text.is_some() || !frame.values.is_empty(),
            "flow_input"
        );
        Ok(frame)
    }

    fn numeric(model: &Network, values: &[f32]) -> Result<Self> {
        ensure!(
            values.len() == model.labels.len()
                && !values.is_empty()
                && values.iter().all(|&v| (-1.0..=1.0).contains(&v)),
            "no_result"
        );
        let categories = if model.is_regression() {
            None
        } else {
            ensure!(
                values.iter().all(|v| *v >= 0.0)
                    && (values.iter().sum::<f32>() - 1.0).abs() < 0.001,
                "no_result"
            );
            Some(model.labels.clone())
        };
        Ok(Self {
            values: model
                .labels
                .iter()
                .cloned()
                .zip(values.iter().copied())
                .collect(),
            categories,
            ..Self::default()
        })
    }

    fn union(inputs: &[&Self]) -> Result<Self> {
        if inputs.len() == 1 {
            return Ok(inputs[0].clone());
        }
        let mut output = Self::default();
        for input in inputs {
            if let Some(text) = &input.text {
                ensure!(output.text.is_none(), "flow_duplicate");
                output.text = Some(text.clone());
            }
            for (name, &value) in &input.values {
                ensure!(
                    output.values.insert(name.clone(), value).is_none(),
                    "flow_duplicate"
                );
            }
        }
        ensure!(output.values.len() <= MAX_CHANNELS, "flow_limit");
        Ok(output)
    }

    fn average(inputs: &[&Self], vote: bool) -> Result<Self> {
        let first = inputs[0];
        ensure!(
            first.text.is_none()
                && !first.values.is_empty()
                && (!vote || first.categories.is_some()),
            "flow_aggregate"
        );
        ensure!(
            inputs.iter().all(|frame| frame.text.is_none()
                && frame.categories == first.categories
                && frame.values.keys().eq(first.values.keys())),
            "flow_aggregate"
        );
        let rows = inputs
            .iter()
            .map(|frame| frame.values.values().copied().collect::<Vec<_>>())
            .collect::<Vec<_>>();
        let views = rows.iter().map(Vec::as_slice).collect::<Vec<_>>();
        let scores = combine(&views, vote);
        Ok(Self {
            values: first.values.keys().cloned().zip(scores).collect(),
            categories: first.categories.clone(),
            ..Self::default()
        })
    }

    fn require_text(&self) -> Result<&str> {
        self.text
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .context("flow_text")
    }

    fn select(&self, names: &[String]) -> Result<BTreeMap<String, f32>> {
        names
            .iter()
            .map(|name| {
                self.values
                    .get(name)
                    .map(|&v| (name.clone(), v))
                    .context("flow_missing_signal")
            })
            .collect()
    }

    fn probabilities(&self) -> Vec<f32> {
        self.categories
            .as_ref()
            .map(|labels| labels.iter().map(|label| self.values[label]).collect())
            .unwrap_or_default()
    }

    fn named_values(&self) -> Option<BTreeMap<String, f32>> {
        (!self.values.is_empty()).then(|| self.values.clone())
    }
}

struct Plan<'a> {
    order: Vec<&'a Node>,
    incoming: BTreeMap<u32, Vec<&'a Edge>>,
    models: BTreeMap<u32, &'a Network>,
    memories: BTreeMap<u32, u32>,
    output: u32,
    rounds: u8,
    reply_tokens: usize,
    work: u64,
}

fn reachable(graph: &Graph, root: u32, reverse: bool) -> BTreeSet<u32> {
    let mut seen = BTreeSet::from([root]);
    let mut queue = VecDeque::from([root]);
    while let Some(id) = queue.pop_front() {
        for edge in &graph.edges {
            let (from, to) = if reverse {
                (edge.to, edge.from)
            } else {
                (edge.from, edge.to)
            };
            if from == id && seen.insert(to) {
                queue.push_back(to);
            }
        }
    }
    seen
}

impl<'a> Plan<'a> {
    fn new(graph: &'a Graph, experts: &'a [Expert]) -> Result<Self> {
        graph.check_draft(experts)?;
        ensure!(!graph.uses_gate(), "flow_mixture");
        let rounds = graph.rounds.unwrap_or(1);
        let reply_tokens = graph.reply_tokens.map(usize::from).unwrap_or(REPLY_TOKENS);
        let terminal = |kind: &str| -> Result<u32> {
            let nodes = graph
                .nodes
                .iter()
                .filter(|node| node.kind == kind)
                .collect::<Vec<_>>();
            ensure!(nodes.len() == 1, "terminals");
            Ok(nodes[0].id)
        };
        let input = terminal("input")?;
        let output = terminal("output")?;
        let nodes = graph
            .nodes
            .iter()
            .map(|n| (n.id, n))
            .collect::<BTreeMap<_, _>>();
        let models = graph
            .nodes
            .iter()
            .filter_map(|n| {
                n.expert
                    .map(|id| (n.id, &experts.iter().find(|e| e.id == id).unwrap().model))
            })
            .collect::<BTreeMap<_, _>>();
        ensure!(!models.is_empty(), "no_expert");
        ensure!(models.values().all(|model| model.epochs > 0), "untrained");
        let work = models
            .values()
            .map(|model| {
                let evaluations = if model.is_reply() {
                    reply_tokens as u64
                } else {
                    1
                };
                (model.params() as u64)
                    .saturating_mul(evaluations)
                    .saturating_mul(u64::from(rounds))
            })
            .fold(0u64, u64::saturating_add);
        ensure!(work <= MAX_WORK, "flow_limit");
        let mut incoming = BTreeMap::new();
        let mut outgoing = BTreeMap::new();
        let mut memories = BTreeMap::new();
        for node in &graph.nodes {
            let ins = graph
                .edges
                .iter()
                .filter(|edge| edge.to == node.id)
                .collect::<Vec<_>>();
            let outs = graph
                .edges
                .iter()
                .filter(|edge| edge.from == node.id)
                .collect::<Vec<_>>();
            ensure!(
                node.kind == "router" || outs.iter().all(|edge| edge.port == 0),
                "ports"
            );
            ensure!(node.kind == "output" || !outs.is_empty(), "dangling");
            match node.kind.as_str() {
                "input" => ensure!(ins.is_empty(), "ports"),
                "output" => ensure!(!ins.is_empty() && outs.is_empty(), "ports"),
                "expert" => ensure!(!ins.is_empty(), "one_input"),
                "aggregate" => ensure!(ins.len() >= 2, "aggregate"),
                "router" => {
                    ensure!(
                        node.keyword.as_ref().is_some_and(|s| !s.trim().is_empty()),
                        "keyword"
                    );
                    ensure!(
                        ins.len() == 1 && outs.len() == 2 && outs[0].port != outs[1].port,
                        "route"
                    );
                }
                "memory" => {
                    ensure!(rounds >= 2, "flow_rounds");
                    ensure!(
                        ins.len() == 1
                            && models
                                .get(&ins[0].from)
                                .is_some_and(|model| model.is_signal()),
                        "flow_memory"
                    );
                    memories.insert(node.id, ins[0].from);
                }
                _ => unreachable!(),
            }
            incoming.insert(node.id, ins);
            outgoing.insert(node.id, outs);
        }
        // Cutting just the update edges into memories must make the graph acyclic.
        let mut degrees = graph
            .nodes
            .iter()
            .map(|node| {
                let degree = if memories.contains_key(&node.id) {
                    0
                } else {
                    incoming[&node.id].len()
                };
                (node.id, degree)
            })
            .collect::<BTreeMap<_, _>>();
        let mut queue = graph
            .nodes
            .iter()
            .filter(|n| degrees[&n.id] == 0)
            .collect::<VecDeque<_>>();
        let mut order = Vec::new();
        while let Some(node) = queue.pop_front() {
            order.push(node);
            for edge in &outgoing[&node.id] {
                if memories.contains_key(&edge.to) {
                    continue;
                }
                let count = degrees.get_mut(&edge.to).unwrap();
                *count -= 1;
                if *count == 0 {
                    queue.push_back(nodes[&edge.to]);
                }
            }
        }
        ensure!(order.len() == graph.nodes.len(), "cycle");
        ensure!(
            reachable(graph, input, false).len() == graph.nodes.len()
                && reachable(graph, output, true).len() == graph.nodes.len(),
            "dangling"
        );

        // Static shapes know expert outputs and learned input names. Only the
        // input terminal has a schema determined by the later request.
        let mut shapes = BTreeMap::<u32, Shape>::new();
        for node in &order {
            let shape = match node.kind.as_str() {
                "input" => Shape {
                    dynamic: true,
                    ..Shape::default()
                },
                "memory" => {
                    let mut shape = Shape::model(models[&memories[&node.id]])?;
                    shape.categories = None;
                    shape
                }
                _ => {
                    let inputs = incoming[&node.id]
                        .iter()
                        .map(|edge| &shapes[&edge.from])
                        .collect::<Vec<_>>();
                    match node.kind.as_str() {
                        "expert" => {
                            let shape = Shape::union(&inputs)?;
                            let model = models[&node.id];
                            if model.is_signal() {
                                shape.require_inputs(model.input_names())?;
                            } else {
                                shape.require_text()?;
                            }
                            Shape::model(model)?
                        }
                        "router" => {
                            inputs[0].require_text()?;
                            inputs[0].clone()
                        }
                        "aggregate" if node.mode.as_deref() != Some("merge") => {
                            Shape::average(&inputs, node.mode.as_deref() == Some("vote"))?
                        }
                        _ => Shape::union(&inputs)?,
                    }
                }
            };
            shapes.insert(node.id, shape);
        }
        Ok(Self {
            order,
            incoming,
            models,
            memories,
            output,
            rounds,
            reply_tokens,
            work,
        })
    }
}

pub(super) fn validate(graph: &Graph, experts: &[Expert]) -> Result<()> {
    Plan::new(graph, experts).map(|_| ())
}

pub(super) fn work_estimate(graph: &Graph, experts: &[Expert]) -> Result<u64> {
    Plan::new(graph, experts).map(|plan| plan.work)
}

fn trace_text(text: Option<&str>) -> (Option<String>, Option<bool>) {
    let Some(text) = text else {
        return (None, None);
    };
    if text.len() <= TRACE_TEXT_BYTES {
        return (Some(text.to_owned()), None);
    }
    let mut end = TRACE_TEXT_BYTES;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    (Some(text[..end].to_owned()), Some(true))
}

// Account conservatively for JSON escapes, field names, numbers and step metadata.
// All named signals are retained; only trace text has a shorter preview.
fn trace_cost(frame: &Frame, raw: &[f32], text: Option<&str>) -> usize {
    256 + frame
        .values
        .keys()
        .map(|name| 48 + name.len() * 6)
        .sum::<usize>()
        + raw.len() * 32
        + frame
            .categories
            .as_ref()
            .map_or(0, |names| names.len() * 32)
        + text.map_or(0, |s| s.len() * 6)
}

struct Activation {
    frame: Frame,
    port: Option<u8>,
}

pub(super) fn run(graph: &Graph, experts: &[Expert], text: &str) -> Result<Prediction> {
    let started = std::time::Instant::now();
    let plan = Plan::new(graph, experts)?;
    let input = Frame::input(text)?;
    let total = plan.models.values().map(|model| model.params()).sum();
    let mut active = BTreeSet::new();
    let mut memories = plan
        .memories
        .iter()
        .map(|(&id, &source)| {
            (
                id,
                Frame {
                    values: plan.models[&source]
                        .labels
                        .iter()
                        .cloned()
                        .map(|name| (name, 0.0))
                        .collect(),
                    ..Frame::default()
                },
            )
        })
        .collect::<BTreeMap<_, _>>();
    let mut trace = Vec::new();
    let mut trace_bytes = 0usize;
    let mut output = None;
    for round in 1..=plan.rounds {
        let mut activations = BTreeMap::<u32, Activation>::new();
        for node in &plan.order {
            let mut raw = vec![];
            let mut port = None;
            let frame = match node.kind.as_str() {
                "input" => input.clone(),
                "memory" => {
                    let Some(frame) = memories.get(&node.id) else {
                        continue;
                    };
                    frame.clone()
                }
                _ => {
                    let inputs = plan.incoming[&node.id]
                        .iter()
                        .filter_map(|edge| {
                            activations
                                .get(&edge.from)
                                .filter(|a| a.port.is_none_or(|p| p == edge.port))
                                .map(|a| &a.frame)
                        })
                        .collect::<Vec<_>>();
                    if inputs.is_empty() {
                        continue;
                    }
                    match node.kind.as_str() {
                        "expert" => {
                            let signal = Frame::union(&inputs)?;
                            let model = plan.models[&node.id];
                            active.insert(node.id);
                            if model.is_reply() {
                                let reply = model
                                    .generate(signal.require_text()?, plan.reply_tokens)
                                    .context("no_result")?;
                                ensure!(reply.len() <= MAX_TEXT, "flow_limit");
                                Frame {
                                    text: Some(reply),
                                    ..Frame::default()
                                }
                            } else {
                                raw = if model.is_signal() {
                                    model
                                        .predict_signals(&signal.select(model.input_names())?)
                                        .context("no_result")?
                                } else {
                                    model.predict(signal.require_text()?).context("no_result")?
                                };
                                Frame::numeric(model, &raw)?
                            }
                        }
                        "router" => {
                            port = Some(u8::from(
                                !inputs[0].require_text()?.to_lowercase().contains(
                                    &node.keyword.as_ref().unwrap().trim().to_lowercase(),
                                ),
                            ));
                            inputs[0].clone()
                        }
                        "aggregate" if node.mode.as_deref() != Some("merge") => {
                            Frame::average(&inputs, node.mode.as_deref() == Some("vote"))?
                        }
                        _ => Frame::union(&inputs)?,
                    }
                }
            };
            let (preview, text_truncated) = trace_text(frame.text.as_deref());
            trace_bytes = trace_bytes.saturating_add(trace_cost(&frame, &raw, preview.as_deref()));
            ensure!(trace_bytes <= MAX_TRACE_BYTES, "flow_limit");
            trace.push(Step {
                id: node.id,
                expert: node.expert,
                kind: node.kind.clone(),
                mode: node.mode.clone(),
                probabilities: frame.probabilities(),
                raw,
                weight: None,
                port,
                values: frame.named_values(),
                text: preview,
                text_truncated,
                round: Some(round),
            });
            activations.insert(node.id, Activation { frame, port });
        }
        // All memories update together, after every combinational node has read the
        // previous snapshot. An inactive source supplies no next-round activation.
        memories = plan
            .memories
            .iter()
            .filter_map(|(&id, &source)| {
                activations.get(&source).map(|a| {
                    (
                        id,
                        Frame {
                            values: a.frame.values.clone(),
                            ..Frame::default()
                        },
                    )
                })
            })
            .collect();
        output = activations.remove(&plan.output).map(|a| a.frame);
    }
    let output = output.context("no_result")?;
    ensure!(
        !output.values.is_empty() || output.text.is_some(),
        "no_result"
    );
    Ok(Prediction {
        labels: output.categories.clone().unwrap_or_default(),
        probabilities: output.probabilities(),
        values: output.named_values(),
        text: output.text,
        rounds: Some(plan.rounds),
        trace,
        total,
        active: active.iter().map(|id| plan.models[id].params()).sum(),
        elapsed_ms: started.elapsed().as_secs_f64() * 1000.0,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::network::{Config, Sample};

    fn trained(id: u32, kind: &str, examples: &[(&str, &str)]) -> Expert {
        let data = examples
            .iter()
            .map(|(text, label)| Sample {
                text: (*text).into(),
                label: (*label).into(),
            })
            .collect::<Vec<_>>();
        let mut model = Network::new(kind, &data, 47 + u64::from(id)).unwrap();
        let config = Config {
            epochs: 1,
            batch: 2,
            rate: 0.02,
            optimizer: "adam".into(),
            accumulation: 1,
            checkpoint: 0,
        };
        model.train_epoch(&data, &config).unwrap();
        Expert {
            id,
            name: format!("Expert {id}"),
            model,
            data,
            config,
            remaining: 0,
            learning: None,
        }
    }

    fn regression(id: u32, input: &str, output: &str) -> Expert {
        let left = format!("{{\"{input}\":-0.8}}");
        let right = format!("{{\"{input}\":0.8}}");
        let a = format!("{{\"{output}\":-0.4}}");
        let b = format!("{{\"{output}\":0.6}}");
        trained(id, "signal", &[(&left, &a), (&right, &b)])
    }

    fn node(id: u32, kind: &str, expert: Option<u32>) -> Node {
        Node {
            id,
            kind: kind.into(),
            expert,
            x: id as f32 * 100.0,
            y: 0.0,
            mode: None,
            keyword: None,
        }
    }

    fn graph(nodes: Vec<Node>, pairs: &[(u32, u32)], rounds: Option<u8>) -> Graph {
        Graph {
            nodes,
            edges: pairs
                .iter()
                .map(|&(from, to)| Edge { from, to, port: 0 })
                .collect(),
            rounds,
            reply_tokens: None,
        }
    }

    fn direct(model: &Network, pairs: &[(&str, f32)]) -> Vec<f32> {
        model
            .predict_signals(
                &pairs
                    .iter()
                    .map(|(name, value)| ((*name).into(), *value))
                    .collect(),
            )
            .unwrap()
    }

    #[test]
    fn text_scores_feed_named_inputs_of_a_different_classifier() {
        let experts = [
            trained(
                1,
                "word",
                &[("urgent delivery", "high"), ("normal shipment", "low")],
            ),
            trained(
                2,
                "signal-classifier",
                &[
                    (r#"{"high":0.8,"low":0.2}"#, "review"),
                    (r#"{"high":0.2,"low":0.8}"#, "accept"),
                ],
            ),
        ];
        let g = graph(
            vec![
                node(1, "input", None),
                node(2, "expert", Some(1)),
                node(3, "expert", Some(2)),
                node(4, "output", None),
            ],
            &[(1, 2), (2, 3), (3, 4)],
            None,
        );
        assert!(g.is_flow(&experts));
        let result = g
            .run(&experts, r#"{"text":"urgent delivery","unused":0.7}"#)
            .unwrap();
        let first = experts[0].model.predict("urgent delivery").unwrap();
        let expected = direct(&experts[1].model, &[("high", first[0]), ("low", first[1])]);
        assert_eq!(result.probabilities, expected);
        assert_eq!(result.labels, experts[1].model.labels);
        assert_eq!(result.rounds, Some(1));
        let first_step = result.trace.iter().find(|step| step.id == 2).unwrap();
        assert_eq!(first_step.values.as_ref().unwrap()["high"], first[0]);
        assert!(!first_step.values.as_ref().unwrap().contains_key("unused"));
        assert!(first_step.text.is_none());
    }

    #[test]
    fn learned_reply_becomes_the_next_experts_actual_text_input() {
        let mut reply = trained(
            1,
            "reply",
            &[
                ("urgent package", "review now"),
                ("urgent shipment", "review now"),
                ("routine package", "wait"),
                ("routine shipment", "wait"),
            ],
        );
        reply.config.epochs = 40;
        for _ in 1..40 {
            reply.model.train_epoch(&reply.data, &reply.config).unwrap();
        }
        let classifier = trained(2, "word", &[("review now", "high"), ("wait", "low")]);
        let experts = [reply, classifier];
        let g = graph(
            vec![
                node(1, "input", None),
                node(2, "expert", Some(1)),
                node(3, "expert", Some(2)),
                node(4, "output", None),
            ],
            &[(1, 2), (2, 3), (3, 4)],
            None,
        );
        let generated = experts[0]
            .model
            .generate("urgent package", REPLY_TOKENS)
            .unwrap();
        assert!(!generated.trim().is_empty());
        let expected = experts[1].model.predict(&generated).unwrap();
        let prediction = g.run(&experts, "urgent package").unwrap();
        assert_eq!(prediction.probabilities, expected);
        assert_eq!(
            prediction
                .trace
                .iter()
                .find(|step| step.id == 2)
                .unwrap()
                .text
                .as_deref(),
            Some(generated.as_str())
        );
    }

    #[test]
    fn keyword_router_transmits_numeric_channels_to_one_branch() {
        let experts = [regression(1, "x", "y"), regression(2, "x", "y")];
        let mut router = node(2, "router", None);
        router.keyword = Some("urgent".into());
        let mut aggregate = node(5, "aggregate", None);
        aggregate.mode = Some("mean".into());
        let mut g = graph(
            vec![
                node(1, "input", None),
                router,
                node(3, "expert", Some(1)),
                node(4, "expert", Some(2)),
                aggregate,
                node(6, "output", None),
            ],
            &[(1, 2), (2, 3), (2, 4), (3, 5), (4, 5), (5, 6)],
            Some(1),
        );
        g.edges
            .iter_mut()
            .find(|edge| edge.from == 2 && edge.to == 4)
            .unwrap()
            .port = 1;
        for (text, which) in [("urgent message", 0), ("normal message", 1)] {
            let request = format!("{{\"text\":\"{text}\",\"x\":0.4}}");
            let result = g.run(&experts, &request).unwrap();
            assert_eq!(
                result.values.unwrap()["y"],
                direct(&experts[which].model, &[("x", 0.4)])[0]
            );
            assert_eq!(result.active, experts[which].model.params());
            assert_eq!(
                result.trace.iter().filter(|s| s.expert.is_some()).count(),
                1
            );
        }
        assert_eq!(
            g.run(&experts, r#"{"x":0.4}"#).unwrap_err().to_string(),
            "flow_text"
        );
    }

    #[test]
    fn rewiring_changes_signal_consumers_and_merge_keeps_distinct_outputs() {
        let experts = [regression(1, "x", "y"), regression(2, "y", "z")];
        let nodes = vec![
            node(1, "input", None),
            node(2, "expert", Some(1)),
            node(3, "expert", Some(2)),
            node(4, "output", None),
        ];
        let chained = graph(nodes.clone(), &[(1, 2), (2, 3), (3, 4)], None);
        let y = direct(&experts[0].model, &[("x", 0.3)])[0];
        let expected = direct(&experts[1].model, &[("y", y)])[0];
        let source_y = if y > 0.0 { -0.9 } else { 0.9 };
        let input = format!("{{\"x\":0.3,\"y\":{source_y}}}");
        let result = chained.run(&experts, &input).unwrap();
        assert_eq!(result.values.unwrap()["z"], expected);
        let alternate = graph(nodes, &[(1, 2), (1, 3), (2, 4), (3, 4)], Some(1));
        let output = alternate.run(&experts, &input).unwrap();
        let expected_alternate = direct(&experts[1].model, &[("y", source_y)])[0];
        assert_eq!(output.values.as_ref().unwrap()["y"], y);
        assert_eq!(output.values.as_ref().unwrap()["z"], expected_alternate);
        assert_ne!(expected, expected_alternate);
        assert!(output.labels.is_empty() && output.probabilities.is_empty());
    }

    #[test]
    fn merge_requires_disjoint_fields_and_mean_requires_compatible_schemas() {
        let experts = [
            regression(1, "x", "a"),
            regression(2, "x", "b"),
            regression(3, "x", "a"),
        ];
        let mut g = Graph::parallel(&[1, 2]);
        assert!(
            g.validate(&experts)
                .unwrap_err()
                .to_string()
                .contains("flow_aggregate")
        );
        g.nodes
            .iter_mut()
            .find(|n| n.kind == "aggregate")
            .unwrap()
            .mode = Some("merge".into());
        let merged = g.run(&experts, r#"{"x":0.1}"#).unwrap().values.unwrap();
        assert_eq!(merged.len(), 2);
        assert_eq!(merged["a"], direct(&experts[0].model, &[("x", 0.1)])[0]);
        assert_eq!(merged["b"], direct(&experts[1].model, &[("x", 0.1)])[0]);
        g.nodes
            .iter_mut()
            .find(|n| n.expert == Some(2))
            .unwrap()
            .expert = Some(3);
        assert_eq!(
            g.validate(&experts).unwrap_err().to_string(),
            "flow_duplicate"
        );
        g.nodes
            .iter_mut()
            .find(|n| n.kind == "aggregate")
            .unwrap()
            .mode = Some("mean".into());
        let mean = g.run(&experts, r#"{"x":0.1}"#).unwrap().values.unwrap();
        let expected = (direct(&experts[0].model, &[("x", 0.1)])[0]
            + direct(&experts[2].model, &[("x", 0.1)])[0])
            / 2.0;
        assert!((mean["a"] - expected).abs() < 1e-6);
    }

    #[test]
    fn missing_and_ambiguous_input_channels_fail_without_ambient_fallback() {
        let experts = [regression(1, "x", "a"), regression(2, "x", "b")];
        let chained = graph(
            vec![
                node(1, "input", None),
                node(2, "expert", Some(1)),
                node(3, "expert", Some(2)),
                node(4, "output", None),
            ],
            &[(1, 2), (2, 3), (3, 4)],
            Some(1),
        );
        assert_eq!(
            chained.validate(&experts).unwrap_err().to_string(),
            "flow_missing_signal"
        );
        let single = Graph::parallel(&[1]);
        assert_eq!(
            single
                .run(&experts, r#"{"y":0.2}"#)
                .unwrap_err()
                .to_string(),
            "flow_missing_signal"
        );
        assert_eq!(
            single
                .run(&experts, r#"{"x":0.2,"x":0.4}"#)
                .unwrap_err()
                .to_string(),
            "flow_duplicate"
        );
        assert_eq!(
            single
                .run(&experts, r#"{"x":1.2}"#)
                .unwrap_err()
                .to_string(),
            "flow_input"
        );
        let merged = graph(
            vec![
                node(1, "input", None),
                node(2, "expert", Some(1)),
                node(3, "output", None),
            ],
            &[(1, 2), (1, 3), (2, 3)],
            Some(1),
        );
        assert_eq!(
            merged
                .run(&experts, r#"{"x":0.2,"a":0.9}"#)
                .unwrap_err()
                .to_string(),
            "flow_duplicate"
        );
    }

    #[test]
    fn controlled_recurrence_reads_only_previous_round_and_resets_per_request() {
        let experts = [
            trained(
                1,
                "signal",
                &[
                    (r#"{"x":-0.8,"m":-0.4}"#, r#"{"y":-0.5}"#),
                    (r#"{"x":0.8,"m":0.4}"#, r#"{"y":0.5}"#),
                ],
            ),
            regression(2, "y", "m"),
        ];
        let mut g = graph(
            vec![
                node(1, "input", None),
                node(2, "expert", Some(1)),
                node(3, "expert", Some(2)),
                node(4, "memory", None),
                node(5, "output", None),
            ],
            &[(1, 2), (4, 2), (2, 3), (3, 4), (3, 5)],
            Some(3),
        );
        let prediction = g.run(&experts, r#"{"x":0.4}"#).unwrap();
        assert_eq!(
            g.flow_work_estimate(&experts).unwrap(),
            3 * prediction.total as u64
        );
        let mut previous = 0.0;
        for round in 1..=3 {
            let memory = prediction
                .trace
                .iter()
                .find(|s| s.id == 4 && s.round == Some(round))
                .unwrap();
            assert_eq!(memory.values.as_ref().unwrap()["m"], previous);
            let y = direct(&experts[0].model, &[("x", 0.4), ("m", previous)])[0];
            previous = direct(&experts[1].model, &[("y", y)])[0];
            let computed = prediction
                .trace
                .iter()
                .find(|s| s.id == 3 && s.round == Some(round))
                .unwrap();
            assert_eq!(computed.values.as_ref().unwrap()["m"], previous);
        }
        assert_eq!(prediction.values.as_ref().unwrap()["m"], previous);
        assert_eq!(prediction.total, prediction.active);
        assert_eq!(prediction.trace.len(), 15);
        assert_eq!(
            g.run(&experts, r#"{"x":0.4}"#).unwrap().values,
            prediction.values
        );
        g.rounds = Some(1);
        assert_eq!(g.validate(&experts).unwrap_err().to_string(), "flow_rounds");
        g.rounds = Some(17);
        assert_eq!(g.validate(&experts).unwrap_err().to_string(), "flow_rounds");
        let cycle = graph(
            vec![
                node(1, "input", None),
                node(2, "expert", Some(1)),
                node(3, "expert", Some(2)),
                node(4, "output", None),
            ],
            &[(1, 2), (2, 3), (3, 2), (3, 4)],
            Some(3),
        );
        assert_eq!(cycle.validate(&experts).unwrap_err().to_string(), "cycle");
    }

    #[test]
    fn legacy_graph_remains_legacy_and_omits_new_fields() {
        let experts = [trained(1, "word", &[("alpha", "a"), ("beta", "b")])];
        let g = Graph::parallel(&[1]);
        assert!(!g.is_flow(&experts));
        let serialized = serde_json::to_value(&g).unwrap();
        assert!(serialized.get("rounds").is_none());
        let restored: Graph = serde_json::from_value(serialized).unwrap();
        assert_eq!(restored, g);
        let prediction = serde_json::to_value(g.run(&experts, "alpha").unwrap()).unwrap();
        assert!(
            prediction.get("values").is_none()
                && prediction.get("text").is_none()
                && prediction.get("rounds").is_none()
        );
        assert!(
            prediction["trace"]
                .as_array()
                .unwrap()
                .iter()
                .all(|s| s.get("round").is_none())
        );
    }

    #[test]
    fn text_preview_truncates_at_a_unicode_boundary_without_changing_the_frame() {
        let input = format!("{}界", "a".repeat(TRACE_TEXT_BYTES - 1));
        let frame = Frame::input(&input).unwrap();
        let (preview, truncated) = trace_text(frame.text.as_deref());
        assert_eq!(preview.unwrap().len(), TRACE_TEXT_BYTES - 1);
        assert_eq!(truncated, Some(true));
        assert_eq!(frame.text.as_deref(), Some(input.as_str()));
    }
}
