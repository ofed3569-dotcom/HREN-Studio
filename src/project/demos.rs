// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Each expert owns its dataset and optimizer. The global tasks are evaluated
//! on separate rows after the independently fitted models are connected.
use super::{DATA, Expert, LearningState, Project};
use crate::{
    graph::{Edge, Graph, Node},
    network::{Config, Network, Sample, parse_training_csv},
};
use anyhow::{Result, bail};

const HEAT: &str = include_str!("../../assets/hren/heat.csv");
const BUDGET: &str = include_str!("../../assets/hren/budget.csv");
const CONTROLLER: &str = include_str!("../../assets/hren/controller.csv");
const ASSESSMENT: &str = include_str!("../../assets/hren/assessment.csv");
const PRIORITY: &str = include_str!("../../assets/hren/priority.csv");
const INTENT: &str = include_str!("../../assets/hren/intent.csv");
const ACTIONS: &str = include_str!("../../assets/hren/actions.csv");
pub const NETWORK_TEST: &str = include_str!("../../assets/hren/network-test.csv");
pub const TEXT_TEST: &str = include_str!("../../assets/hren/text-test.csv");

/// Bundled small datasets are also available when creating an individual expert.
pub fn example_data(kind: &str) -> Result<Vec<Sample>> {
    let source = match kind {
        "word" | "char" | "hybrid" => DATA,
        "signal" => HEAT,
        "signal-classifier" => PRIORITY,
        "reply" => INTENT,
        _ => bail!("dataset"),
    };
    parse_training_csv(source, kind)
}

fn add(
    project: &mut Project,
    kind: &str,
    name: &str,
    source: &str,
    epochs: usize,
    batch: usize,
    rate: f32,
) -> Result<()> {
    let id = project.next_id()?;
    let data = parse_training_csv(source, kind)?;
    let seed = 41 + u64::from(id);
    let model = Network::new(kind, &data, seed)?;
    project.experts.push(Expert {
        id,
        name: name.into(),
        model,
        data,
        config: Config {
            epochs,
            rate,
            batch,
            optimizer: "adam".into(),
            accumulation: 1,
            checkpoint: 0,
        },
        remaining: epochs,
        learning: Some(LearningState::new("example", seed, true)),
    });
    Ok(())
}

fn node(id: u32, kind: &str, x: f32, y: f32, expert: Option<u32>) -> Node {
    Node {
        id,
        kind: kind.into(),
        expert,
        x,
        y,
        mode: None,
        keyword: None,
    }
}

fn edges(pairs: &[(u32, u32)]) -> Vec<Edge> {
    pairs
        .iter()
        .map(|&(from, to)| Edge { from, to, port: 0 })
        .collect()
}

fn label<'a>(ru: bool, english: &'a str, russian: &'a str) -> &'a str {
    if ru { russian } else { english }
}

fn network(ru: bool) -> Result<Project> {
    let mut p = Project::new(label(ru, "Thermal control", "Управление охлаждением"))?;
    p.demo_scenario = Some("network".into());
    p.example_input = Some(r#"{"load":0.72,"ambient":0.38,"price":0.25,"reserve":0.8}"#.into());
    for (name, data, epochs, batch) in [
        (label(ru, "Heat", "Тепловая нагрузка"), HEAT, 48, 16),
        (label(ru, "Budget", "Бюджет энергии"), BUDGET, 48, 16),
        (label(ru, "Cooling", "Охлаждение"), CONTROLLER, 48, 32),
        (label(ru, "Assessment", "Оценка"), ASSESSMENT, 48, 32),
    ] {
        add(&mut p, "signal", name, data, epochs, batch, 0.015)?;
    }
    // Cooling reads its previous prediction through a one-round memory node.
    // The assessment consumes independent heat/budget estimates and cooling.
    p.graph = Graph {
        rounds: Some(6),
        reply_tokens: None,
        nodes: vec![
            node(1, "input", 0., 160., None),
            node(2, "expert", 210., 25., Some(1)),
            node(3, "expert", 210., 270., Some(2)),
            node(4, "expert", 420., 160., Some(3)),
            node(5, "memory", 420., 390., None),
            node(6, "expert", 630., 160., Some(4)),
            node(7, "output", 840., 160., None),
        ],
        edges: edges(&[
            (1, 2),
            (1, 3),
            (2, 4),
            (3, 4),
            (5, 4),
            (4, 5),
            (2, 6),
            (3, 6),
            (4, 6),
            (6, 7),
        ]),
    };
    Ok(p)
}

fn text_flow(ru: bool) -> Result<Project> {
    let mut p = Project::new(label(ru, "Message to action", "От запроса к действию"))?;
    p.demo_scenario = Some("text-flow".into());
    p.example_input = Some("urgent package".into());
    add(
        &mut p,
        "reply",
        label(ru, "Intent", "Намерение"),
        INTENT,
        70,
        16,
        0.012,
    )?;
    add(
        &mut p,
        "reply",
        label(ru, "Action", "Действие"),
        ACTIONS,
        85,
        8,
        0.012,
    )?;
    p.graph = Graph {
        rounds: Some(1),
        reply_tokens: None,
        nodes: vec![
            node(1, "input", 0., 130., None),
            node(2, "expert", 250., 130., Some(1)),
            node(3, "expert", 500., 130., Some(2)),
            node(4, "output", 750., 130., None),
        ],
        edges: edges(&[(1, 2), (2, 3), (3, 4)]),
    };
    Ok(p)
}

fn helpdesk(ru: bool) -> Result<Project> {
    let mut p = Project::new(label(ru, "Help desk", "Поддержка"))?;
    for (kind, name) in [
        ("word", label(ru, "Keywords", "Слова")),
        ("char", label(ru, "Spelling", "Написание")),
        ("hybrid", label(ru, "Phrases", "Фразы")),
    ] {
        add(&mut p, kind, name, DATA, 12, 16, 0.01)?;
    }
    p.graph = Graph::parallel(&[1, 2, 3]);
    Ok(p)
}

pub(crate) fn plan(scenario: &str, ru: bool) -> Result<Project> {
    let p = match scenario {
        "helpdesk" => helpdesk(ru)?,
        "network" => network(ru)?,
        "text-flow" => text_flow(ru)?,
        _ => bail!("demo"),
    };
    p.validate()?;
    Ok(p)
}
