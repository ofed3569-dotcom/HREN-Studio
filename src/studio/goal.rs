// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Bounded derivative-free optimization of the actual graph output.
use crate::{
    graph::{Graph, Prediction},
    network::{Sample, parse_signal_json, random},
    project::{LearningState, Project, check_memory},
    system,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

const MAX_ITERATIONS: usize = 128;
const MAX_ROWS: usize = 256;
const MAX_DATA: usize = 4 * 1024 * 1024;
const MAX_TEXT: usize = 16384;
const MAX_TOKENS: usize = 64;
const MAX_WORK: u64 = 2_000_000_000;

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GoalConfig {
    pub iterations: usize,
    pub step: f32,
    pub seed: u64,
}

#[derive(Clone, Debug, Serialize)]
pub(super) struct GoalReport {
    pub done: usize,
    pub total: usize,
    pub initial_loss: f64,
    pub loss: f64,
    pub reward: f64,
    pub accepted: usize,
    pub stopped: bool,
    pub expert: Option<u32>,
    pub accepted_experts: Vec<u32>,
}

enum Target<'a> {
    Signal(BTreeMap<String, f32>),
    Class(&'a str),
    Reply(Vec<&'a str>),
}

fn targets<'a>(task: &str, data: &'a [Sample]) -> Result<Vec<Target<'a>>> {
    ensure!(
        (1..=MAX_ROWS).contains(&data.len()),
        "Goal dataset requires 1 to {MAX_ROWS} rows"
    );
    let mut bytes = 0;
    let mut result = Vec::with_capacity(data.len());
    for row in data {
        ensure!(
            !row.text.trim().is_empty()
                && row.text.len() <= MAX_TEXT
                && !row.label.trim().is_empty()
                && row.label.len() <= MAX_TEXT,
            "Invalid goal example"
        );
        bytes += row.text.len() + row.label.len();
        ensure!(bytes <= MAX_DATA, "Goal dataset exceeds 4 MiB");
        let target = match task {
            "signal" => Target::Signal(parse_signal_json(&row.label)?),
            "class" => Target::Class(&row.label),
            "reply" => {
                let tokens: Vec<_> = row.label.split_whitespace().collect();
                ensure!(
                    (1..=MAX_TOKENS).contains(&tokens.len()),
                    "Invalid goal response length"
                );
                Target::Reply(tokens)
            }
            _ => bail!("Unsupported goal task"),
        };
        result.push(target);
    }
    if let Some(Target::Signal(first)) = result.first() {
        for target in &result {
            let Target::Signal(values) = target else {
                bail!("Inconsistent goal task")
            };
            ensure!(
                values.keys().eq(first.keys()),
                "Goal signal fields must match across examples"
            );
        }
    }
    Ok(result)
}

/// Levenshtein distance over the actual generated token sequence.
fn token_distance(expected: &[&str], actual: &[&str]) -> usize {
    let mut previous: Vec<usize> = (0..=actual.len()).collect();
    let mut current = vec![0; previous.len()];
    for (i, &left) in expected.iter().enumerate() {
        current[0] = i + 1;
        for (j, &right) in actual.iter().enumerate() {
            current[j + 1] = (previous[j] + usize::from(left != right))
                .min(previous[j + 1] + 1)
                .min(current[j] + 1);
        }
        std::mem::swap(&mut previous, &mut current);
    }
    previous[actual.len()]
}

fn row_loss(prediction: Prediction, target: &Target<'_>) -> Result<f64> {
    let loss = match target {
        Target::Signal(expected) => {
            ensure!(
                prediction.probabilities.is_empty(),
                "Expected numeric graph outputs"
            );
            let values = prediction.values.context("Missing numeric graph outputs")?;
            ensure!(
                values.keys().eq(expected.keys()),
                "Goal output fields do not match graph outputs"
            );
            values
                .iter()
                .map(|(name, actual)| (f64::from(*actual) - f64::from(expected[name])).powi(2))
                .sum::<f64>()
                / expected.len() as f64
        }
        Target::Class(expected) => {
            let index = prediction
                .labels
                .iter()
                .position(|label| label == *expected)
                .context("Goal class is absent from graph outputs")?;
            ensure!(
                prediction.probabilities.len() == prediction.labels.len()
                    && prediction
                        .probabilities
                        .iter()
                        .all(|p| (0.0..=1.0).contains(p))
                    && (prediction.probabilities.iter().sum::<f32>() - 1.0).abs() < 0.001,
                "Expected graph class probabilities"
            );
            -f64::from(prediction.probabilities[index]).max(1e-12).ln()
        }
        Target::Reply(expected) => {
            let generated = prediction.text.context("Missing graph response")?;
            let actual: Vec<_> = generated.split_whitespace().take(MAX_TOKENS + 1).collect();
            ensure!(
                actual.len() <= MAX_TOKENS,
                "Graph response exceeds the goal token limit"
            );
            token_distance(expected, &actual) as f64 / expected.len().max(actual.len()) as f64
        }
    };
    ensure!(loss.is_finite() && loss >= 0.0, "Invalid graph goal loss");
    Ok(loss)
}

struct Objective<'a> {
    graph: &'a Graph,
    data: &'a [Sample],
    targets: Vec<Target<'a>>,
}

impl Objective<'_> {
    fn score(&self, project: &Project, stop: &impl Fn() -> bool) -> Result<Option<f64>> {
        let mut loss = 0.0;
        for (row, target) in self.data.iter().zip(&self.targets) {
            if stop() {
                return Ok(None);
            }
            let prediction =
                self.graph
                    .run_with(&project.experts, &row.text, project.mixture.as_ref())?;
            loss += row_loss(prediction, target)?;
        }
        if stop() {
            return Ok(None);
        }
        Ok(Some(loss / self.data.len() as f64))
    }

    fn trial(
        &self,
        project: &mut Project,
        index: usize,
        seed: u64,
        step: f32,
        stop: &impl Fn() -> bool,
    ) -> Result<Option<f64>> {
        let candidate = project.experts[index].model.goal_candidate(seed, step)?;
        let original = std::mem::replace(&mut project.experts[index].model, candidate);
        let result = self.score(project, stop);
        // Restore the original expert before returning, including cancellation
        // and inference errors. The caller commits a selected direction separately.
        project.experts[index].model = original;
        result
    }
}

fn candidates(
    project: &Project,
    graph: &Graph,
    rows: usize,
    cfg: GoalConfig,
) -> Result<Vec<usize>> {
    ensure!(
        (1..=MAX_ITERATIONS).contains(&cfg.iterations),
        "Goal iterations must be 1 to {MAX_ITERATIONS}"
    );
    ensure!(
        cfg.step.is_finite() && (0.00001..=0.5).contains(&cfg.step),
        "Goal step must be between 0.00001 and 0.5"
    );
    project.validate()?;
    graph.validate_with(&project.experts, project.mixture.as_ref())?;
    let ids: BTreeSet<_> = graph.nodes.iter().filter_map(|n| n.expert).collect();
    let indices = ids
        .iter()
        .map(|id| {
            project
                .experts
                .iter()
                .position(|e| e.id == *id)
                .context("Goal expert is absent")
        })
        .collect::<Result<Vec<_>>>()?;
    ensure!(!indices.is_empty(), "Goal graph has no experts");
    ensure!(
        indices
            .iter()
            .all(|&index| project.experts[index].model.epochs > 0),
        "Goal graph requires trained experts"
    );
    ensure!(
        indices
            .iter()
            .all(|&index| project.experts[index].remaining == 0),
        "paused"
    );
    let largest = indices
        .iter()
        .map(|&index| project.experts[index].model.params())
        .max()
        .unwrap_or(0);
    let graph_work = if graph.is_flow(&project.experts) {
        graph.flow_work_estimate(&project.experts)?
    } else {
        let experts = graph
            .nodes
            .iter()
            .filter_map(|n| n.expert)
            .map(|id| project.by_id(id).map(|e| e.model.params() as u64))
            .collect::<Result<Vec<_>>>()?
            .into_iter()
            .sum::<u64>();
        let gate = if graph.uses_gate() {
            project
                .mixture
                .as_ref()
                .map_or(0, |m| m.gate.params() as u64)
        } else {
            0
        };
        experts.saturating_add(gate)
    };
    let iterations = cfg.iterations as u64;
    let work = graph_work
        .saturating_mul(rows as u64)
        .saturating_mul(1 + 2 * iterations)
        .saturating_add(
            (largest as u64)
                .saturating_mul(iterations)
                .saturating_mul(3),
        );
    ensure!(
        work <= MAX_WORK,
        "Goal optimization exceeds the CPU work limit"
    );
    let largest_bytes = indices
        .iter()
        .map(|&index| project.experts[index].model.bytes())
        .max()
        .unwrap_or(0);
    check_memory(
        system::available(),
        largest_bytes.saturating_add(32 * 1024 * 1024),
    )?;
    Ok(indices)
}

/// Minimize a supervised graph-level objective through two-sided random
/// directions. Only a strictly better, fully evaluated update is committed.
pub(super) fn train(
    project: &mut Project,
    graph: &Graph,
    task: &str,
    data: &[Sample],
    config: GoalConfig,
    stop: &impl Fn() -> bool,
    progress: &impl Fn(&GoalReport),
) -> Result<GoalReport> {
    ensure!(!stop(), "cancelled");
    let objective = Objective {
        graph,
        data,
        targets: targets(task, data)?,
    };
    let indices = candidates(project, graph, data.len(), config)?;
    let initial_loss = objective.score(project, stop)?.context("cancelled")?;
    let mut report = GoalReport {
        done: 0,
        total: config.iterations,
        initial_loss,
        loss: initial_loss,
        reward: -initial_loss,
        accepted: 0,
        stopped: false,
        expert: None,
        accepted_experts: vec![],
    };
    let mut state = config.seed;
    progress(&report);
    for _ in 0..config.iterations {
        if stop() {
            report.stopped = true;
            break;
        }
        let index = indices[(random(&mut state) % indices.len() as u64) as usize];
        let seed = random(&mut state);
        let Some(plus) = objective.trial(project, index, seed, config.step, stop)? else {
            report.stopped = true;
            break;
        };
        let Some(minus) = objective.trial(project, index, seed, -config.step, stop)? else {
            report.stopped = true;
            break;
        };
        if stop() {
            report.stopped = true;
            break;
        }
        let (loss, step) = if plus <= minus {
            (plus, config.step)
        } else {
            (minus, -config.step)
        };
        let expert = &mut project.experts[index];
        if loss < report.loss {
            let candidate = expert.model.goal_candidate(seed, step)?;
            let mut learning = expert
                .learning
                .clone()
                .unwrap_or_else(|| LearningState::new("goal", config.seed, false));
            learning.exposure = expert.known_exposure()?.into_owned();
            learning.exposure.complete = false;
            learning.source = "goal".into();
            learning.seed = config.seed;
            learning.history.clear();
            if stop() {
                report.stopped = true;
                break;
            }
            expert.model = candidate;
            expert.remaining = 0;
            expert.learning = Some(learning);
            report.loss = loss;
            report.reward = -loss;
            report.accepted += 1;
            if !report.accepted_experts.contains(&expert.id) {
                report.accepted_experts.push(expert.id);
                report.accepted_experts.sort_unstable();
            }
        }
        report.expert = Some(expert.id);
        report.done += 1;
        progress(&report);
    }
    if report.stopped {
        progress(&report);
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        network::{Config, Network, parse_training_csv},
        project::Expert,
    };
    use std::cell::Cell;

    fn example() -> Result<(Project, Vec<Sample>)> {
        let data = parse_training_csv("in:x,out:y\n0,-0.7", "signal")?;
        let goal = parse_training_csv("in:x,out:y\n0,0.7", "signal")?;
        let config = Config {
            epochs: 1,
            batch: 1,
            rate: 0.01,
            optimizer: "adam".into(),
            accumulation: 1,
            checkpoint: 0,
        };
        let mut model = Network::new_sized("signal", &data, 42, 8)?;
        model.train_epoch(&data, &config)?;
        let mut project = Project::new("Goal test")?;
        project.experts.push(Expert {
            id: 1,
            name: "Signal".into(),
            model,
            data,
            config,
            remaining: 0,
            learning: None,
        });
        project.graph = Graph::parallel(&[1]);
        Ok((project, goal))
    }

    fn config() -> GoalConfig {
        GoalConfig {
            iterations: 24,
            step: 0.12,
            seed: 77,
        }
    }

    #[test]
    fn actual_graph_goal_improves_and_repeats() -> Result<()> {
        let (mut project, data) = example()?;
        let mut repeated = project.clone();
        let graph = project.graph.clone();
        let outcome = train(
            &mut project,
            &graph,
            "signal",
            &data,
            config(),
            &|| false,
            &|_| {},
        )?;
        let other = train(
            &mut repeated,
            &graph,
            "signal",
            &data,
            config(),
            &|| false,
            &|_| {},
        )?;
        assert!(outcome.accepted > 0 && outcome.loss < outcome.initial_loss);
        assert_eq!(outcome.loss, other.loss);
        assert_eq!(
            serde_json::to_value(&project)?,
            serde_json::to_value(&repeated)?
        );
        assert_eq!(outcome.done, config().iterations);
        assert_eq!(project.experts[0].model.epochs, 1);
        let state = project.experts[0]
            .learning
            .as_ref()
            .context("missing learning state")?;
        assert_eq!(state.source, "goal");
        assert!(!state.exposure.complete && !state.exposure.training.is_empty());
        assert!(state.history.is_empty());
        project.validate()?;
        Ok(())
    }

    #[test]
    fn stop_mid_trial_restores_original() -> Result<()> {
        let (mut project, data) = example()?;
        let graph = project.graph.clone();
        let before = serde_json::to_value(&project)?;
        let armed = Cell::new(false);
        let calls = Cell::new(0);
        let stop = || {
            if !armed.get() {
                return false;
            }
            calls.set(calls.get() + 1);
            calls.get() >= 2
        };
        let progress = |report: &GoalReport| {
            if report.done == 0 {
                armed.set(true);
            }
        };
        let report = train(
            &mut project,
            &graph,
            "signal",
            &data,
            config(),
            &stop,
            &progress,
        )?;
        assert!(report.stopped);
        assert_eq!(report.done, 0);
        assert_eq!(report.accepted, 0);
        assert_eq!(before, serde_json::to_value(&project)?);
        Ok(())
    }

    #[test]
    fn invalid_goals_preserve_project_and_distance_is_bounded() -> Result<()> {
        let (mut project, data) = example()?;
        let graph = project.graph.clone();
        let before = serde_json::to_value(&project)?;
        let oversized = GoalConfig {
            iterations: MAX_ITERATIONS + 1,
            ..config()
        };
        assert!(
            train(
                &mut project,
                &graph,
                "signal",
                &data,
                oversized,
                &|| false,
                &|_| {}
            )
            .is_err()
        );
        assert!(
            train(
                &mut project,
                &graph,
                "class",
                &data,
                config(),
                &|| false,
                &|_| {}
            )
            .is_err()
        );
        assert_eq!(before, serde_json::to_value(&project)?);
        assert_eq!(token_distance(&["a", "b"], &["a", "b"]), 0);
        assert_eq!(token_distance(&["a", "b"], &["c"]), 2);
        Ok(())
    }
}
