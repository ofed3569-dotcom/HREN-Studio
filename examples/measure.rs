// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Reproducible, local timing exercise. The optional worker is never started implicitly.
use anyhow::{Result, ensure};
use hren_studio::{compat::Runner, project::Project, system};
use std::time::Instant;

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
