// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Reproducible, local timing exercise. The optional worker is never started implicitly.
use anyhow::{Result, ensure};
use hren_studio::studio::{Files, Studio};
use hren_studio::{compat::Runner, project::Project, system};
use serde_json::{Value, json};
use std::time::Instant;

struct Offline;
impl Files for Offline {
    fn choose(&self, _: &str, _: bool) -> Option<std::path::PathBuf> {
        None
    }
}

fn compare_demo() -> Result<()> {
    let session = Studio::default();
    let run = |cmd: &str, body: Value| session.request(cmd, &body, &Offline);
    let demo = run("demo", Value::Null)?;
    let graph = &demo["project"]["graph"];
    let show = |phase: &str, graph: &Value| -> Result<()> {
        let scores = run("evaluate", json!({"graph":graph,"demo":true}))?;
        for summary in scores["systems"].as_array().unwrap() {
            println!(
                "{phase}: {} correct={}/{} macro-F1={:.5} ties={} matrix={}",
                summary["name"].as_str().unwrap_or("current"),
                summary["correct"],
                summary["total"],
                summary["macroF1"].as_f64().unwrap(),
                summary["ties"],
                summary["matrix"]
            );
        }
        Ok(())
    };
    show("Before training the gate", graph)?;
    run("saveVariant", json!({"graph":graph,"name":"mean"}))?;
    let t = Instant::now();
    let result = run("trainMixture", json!({"graph":graph}))?;
    let g = &result["project"]["graph"];
    println!(
        "Joint update (8 epochs): {:.3} ms, gate {}",
        t.elapsed().as_secs_f64() * 1000.,
        result["project"]["mixture"]
    );
    show("After joint training", g)?;
    for _ in 0..2 {
        let answer = run(
            "reply",
            json!({"graph":g,"text":"Please send my invoice","ru":false}),
        )?;
        println!(
            "Reply: {} | {} params, {:.4} ms, first call={}",
            answer["text"],
            answer["generator_params"],
            answer["elapsed_ms"].as_f64().unwrap(),
            answer["cold"]
        );
    }
    Ok(())
}

fn main() -> Result<()> {
    let start = Instant::now();
    let p = Project::demo()?;
    println!(
        "Create and train three experts: {:.3} ms",
        start.elapsed().as_secs_f64() * 1000.
    );
    let inputs = [
        ("Where is my delivery?", "Delivery"),
        ("I paid twice by card", "Billing"),
        ("Please refund this item", "Returns"),
        ("Где сейчас мой заказ?", "Delivery"),
        ("Нужен чек на оплату", "Billing"),
        ("Как обменять товар?", "Returns"),
    ];
    let mut hits = 0;
    for (q, y) in inputs {
        let r = p.graph.run(&p.experts, q)?;
        let best = r
            .probabilities
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.total_cmp(b.1))
            .unwrap()
            .0;
        hits += usize::from(r.labels[best] == y);
        println!(
            "{q} -> {} {:?} (expected {y})",
            r.labels[best], r.probabilities
        );
    }
    let mut times = vec![];
    for _ in 0..500 {
        let r = p.graph.run(&p.experts, inputs[0].0)?;
        times.push(r.elapsed_ms);
    }
    times.sort_by(f64::total_cmp);
    println!(
        "Fixture {hits}/6, n=500, median {:.5} ms, p95 {:.5} ms, working set {:?} bytes",
        times[249],
        times[474],
        system::rss()
    );
    compare_demo()?;
    if let Some(device) = std::env::args().nth(1) {
        ensure!(
            matches!(device.as_str(), "cuda" | "cpu"),
            "Use cpu or cuda for an explicitly configured local worker."
        );
        let runner = Runner::default();
        for _ in 0..2 {
            let answer = runner.run(
                "What is 2 + 2? Answer briefly.",
                "",
                vec![],
                8,
                device == "cuda",
            )?;
            println!(
                "{}: {} s, {} tokens, {}",
                answer["backend"], answer["seconds"], answer["generated_tokens"], answer["text"]
            );
        }
        let answer = runner.run(
            "What is 2 + 2?",
            "",
            vec!["3".into(), "4".into(), "5".into()],
            0,
            device == "cuda",
        )?;
        println!(
            "{} models, {} s, selected index {}, scores {}",
            answer["active_models"],
            answer["seconds"],
            answer["answer"]["selected"],
            answer["answer"]["probabilities"]
        );
        runner.release()?;
        ensure!(runner.status()["loaded"] == false, "Worker still resident");
    }
    Ok(())
}
