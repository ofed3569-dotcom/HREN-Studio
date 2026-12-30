// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

use anyhow::Result;
use hren_studio::{
    graph::{Edge, Graph},
    project::{Project, check_memory, read_limited},
    studio::{Files, Studio},
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::{Duration, Instant},
};

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "hren-test-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Files for Temp {
    fn choose(&self, ext: &str, _: bool) -> Option<PathBuf> {
        Some(self.0.join(format!("Пример.{ext}")))
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        if self.0.parent() == Some(std::env::temp_dir().as_path())
            && self
                .0
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("hren-test-")
        {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
fn templates() -> BTreeMap<String, Graph> {
    serde_json::from_str(include_str!("graphs.json")).unwrap()
}
fn blank() -> Value {
    json!({"nodes":[],"edges":[]})
}
#[test]
fn validate_the_entire_training_plan_before_starting() -> Result<()> {
    let mut p = Project::demo()?;
    let first = &mut p.experts[0];
    first.model.epochs = 99_999;
    first.remaining = 1;
    first.check()?;
    first.remaining = 2;
    assert_eq!(first.check().unwrap_err().to_string(), "config");
    Ok(())
}

#[test]
fn account_for_json_escapes_before_training() -> Result<()> {
    let mut p = Project::demo()?;
    let row = &mut p.experts[0].data[0];
    row.text = "\u{1}".repeat(16_383);
    let escaped = row.clone();
    p.experts[0].data.extend(std::iter::repeat_n(escaped, 220));
    assert_eq!(p.validate().unwrap_err().to_string(), "size");
    Ok(())
}
fn config(epochs: usize) -> Value {
    json!({"epochs":epochs,"rate":0.01,"batch":16,"accumulation":1,"optimizer":"adam","checkpoint":0})
}

#[test]
fn ui_graphs_execute_the_specified_operations() -> Result<()> {
    let p = Project::demo()?;
    let graphs = templates();
    let text = "urgent parcel refund";
    let predictions = p
        .experts
        .iter()
        .map(|e| e.model.predict(text))
        .collect::<Result<Vec<_>>>()?;
    let single = graphs["single"].run(&p.experts, text)?;
    assert_eq!(single.probabilities, predictions[0]);
    let parallel = graphs["parallel"].run(&p.experts, text)?;
    let serial = graphs["sequential"].run(&p.experts, text)?;
    let nested = graphs["hierarchical"].run(&p.experts, text)?;
    for i in 0..3 {
        let [a, b, c] = [predictions[0][i], predictions[1][i], predictions[2][i]];
        assert!((parallel.probabilities[i] - (a + b + c) / 3.).abs() < 1e-6);
        assert!((serial.probabilities[i] - ((a + b) * 0.25 + c * 0.5)).abs() < 1e-6);
        assert!((nested.probabilities[i] - ((a + b) * 0.25 + c * 0.5)).abs() < 1e-6);
    }
    assert_ne!(parallel.probabilities, nested.probabilities);
    assert_ne!(serial.trace[2].raw, serial.trace[2].probabilities);
    assert_eq!((parallel.active, parallel.total), (33161, 33161));
    let mut vote = graphs["parallel"].clone();
    vote.nodes
        .iter_mut()
        .find(|n| n.kind == "aggregate")
        .unwrap()
        .mode = Some("vote".into());
    let shares = vote.run(&p.experts, text)?.probabilities;
    assert_ne!(shares, parallel.probabilities);
    for v in shares {
        assert!((v * 3. - (v * 3.).round()).abs() < 1e-5);
    }
    Ok(())
}

#[test]
fn router_runs_only_one_branch() -> Result<()> {
    let p = Project::demo()?;
    let mut graph = templates().remove("routed").unwrap();
    let mut calls = vec![];
    for (q, index) in [("URGENT delivery", 0), ("delivery", 1)] {
        let r = graph.run(&p.experts, q)?;
        assert_eq!(r.probabilities, p.experts[index].model.predict(q)?);
        assert_eq!(r.active, 8323);
        assert_eq!(r.total, 16646);
        calls.extend(r.trace.iter().filter_map(|s| s.expert));
    }
    assert_eq!(calls, [1, 2]);
    graph
        .nodes
        .iter_mut()
        .find(|n| n.kind == "router")
        .unwrap()
        .keyword = None;
    assert!(graph.validate(&p.experts).is_err());
    Ok(())
}

#[test]
fn reject_cycles_wrong_types_duplicates_and_incompatible_classes() -> Result<()> {
    let mut p = Project::demo()?;
    let mut g = templates().remove("sequential").unwrap();
    g.edges[0].to = 4;
    g.edges[2].from = 3;
    g.edges[2].to = 2;
    assert_eq!(g.validate(&p.experts).unwrap_err().to_string(), "cycle");
    let mut g = p.graph.clone();
    g.edges.push(g.edges[0].clone());
    assert!(g.validate(&p.experts).is_err());
    g = p.graph.clone();
    g.edges[0].from = 6;
    assert!(g.validate(&p.experts).is_err());
    g = p.graph.clone();
    g.edges.push(Edge {
        from: 1,
        to: 6,
        port: 0,
    });
    assert!(g.validate(&p.experts).is_err());
    g = p.graph.clone();
    g.nodes[1].x = f32::NAN;
    assert!(g.check_draft(&p.experts).is_err());
    p.experts[1].model.labels.reverse();
    assert_eq!(
        p.graph.validate(&p.experts).unwrap_err().to_string(),
        "incompatible"
    );
    assert!(p.validate().is_err());
    Ok(())
}

#[test]
fn csv_train_add_without_changing_first_export_and_restart() -> Result<()> {
    let files = Temp::new();
    let app = Studio::new(&files.0)?;
    let rpc = |cmd: &str, v: Value| app.request(cmd, &v, &files);
    rpc("new", json!({"name":"Inbox"}))?;
    fs::write(
        files.choose("csv", false).unwrap(),
        "text,label\ncat,pet\nbus,vehicle\ndog,pet\ncar,vehicle\n",
    )?;
    assert_eq!(rpc("csv", json!({}))?["rows"], 4);
    let add = |name: &str, kind: &str| json!({"graph":blank(),"name":name,"kind":kind,"source":"csv","config":config(8)});
    rpc("add", add("One", "word"))?;
    rpc("export", json!({"id":1}))?;
    let first = fs::read(files.choose("expert", false).unwrap())?;
    assert!(!String::from_utf8_lossy(&first).contains("cat"));
    rpc("csv", json!({}))?;
    rpc("add", add("Two", "char"))?;
    rpc("export", json!({"id":1}))?;
    assert_eq!(fs::read(files.choose("expert", false).unwrap())?, first);
    let mut g = Graph::parallel(&[1, 2]);
    g.nodes[1].x = -19.75;
    let input = json!({"text":"cat","graph":g,"compare":1});
    let before = rpc("predict", input.clone())?;
    rpc("save", json!({"graph":g}))?;
    let restarted = Studio::new(&files.0)?;
    let reopened = restarted.request("recent", &json!({"index":0}), &files)?;
    assert_eq!(reopened["project"]["graph"], json!(g));
    let after = restarted.request("predict", &input, &files)?;
    for key in ["result", "baseline"] {
        assert_eq!(before[key]["probabilities"], after[key]["probabilities"]);
    }
    let added = rpc("import", json!({"graph":g}))?;
    assert_eq!(added["project"]["experts"][2]["samples"], 0);
    assert_eq!(
        rpc("predict", json!({"text":"cat","single":3}))?["result"]["probabilities"],
        before["baseline"]["probabilities"]
    );
    Ok(())
}

#[test]
fn bad_files_do_not_replace_current_project_or_previous_save() -> Result<()> {
    let f = Temp::new();
    let s = Studio::new(&f.0)?;
    let p = s.request("demo", &Value::Null, &f)?;
    let file = f.choose("hren", false).unwrap();
    for bad in [
        "{",
        "null",
        "{\"format\":77,\"name\":\"X\",\"experts\":[],\"graph\":{\"nodes\":[],\"edges\":[]}}",
    ] {
        fs::write(&file, bad)?;
        assert!(s.request("open", &Value::Null, &f).is_err());
        assert_eq!(
            s.request("state", &Value::Null, &f)?["project"],
            p["project"]
        );
    }
    let mut project = Project::demo()?;
    project.save(&file)?;
    let previous = fs::read(&file)?;
    project.experts[0].model.labels.clear();
    assert!(project.save(&file).is_err());
    assert_eq!(previous, fs::read(&file)?);
    fs::write(f.choose("expert", false).unwrap(), b"{}")?;
    assert!(
        s.request("import", &json!({"graph":p["project"]["graph"]}), &f)
            .is_err()
    );
    assert_eq!(
        s.request("state", &Value::Null, &f)?["project"],
        p["project"]
    );
    Ok(())
}

#[test]
fn bounded_reads_and_memory_admission() -> Result<()> {
    assert!(check_memory(Some(32 * 1024 * 1024 + 10), 10).is_err());
    assert!(check_memory(Some(32 * 1024 * 1024 + 11), 10).is_ok());
    assert!(check_memory(Some(0), usize::MAX).is_err());
    let f = Temp::new();
    let path = f.0.join("oversize.hren");
    fs::write(&path, b"0123456789")?;
    assert!(read_limited(&path, 9).is_err());
    assert_eq!(read_limited(&path, 10)?, b"0123456789");
    Ok(())
}

#[test]
fn stop_checkpoint_and_resume_after_restart() -> Result<()> {
    let files = Arc::new(Temp::new());
    let app = Arc::new(Studio::new(&files.0)?);
    app.request("new", &json!({"name":"Interrupt"}), files.as_ref())?;
    let (a, f) = (app.clone(), files.clone());
    let run = std::thread::spawn(move || {
        a.request("add",&json!({"graph":blank(),"kind":"word","name":"One","source":"example","config":config(160)}),f.as_ref())
    });
    let start = Instant::now();
    loop {
        let progress = app.request("progress", &Value::Null, files.as_ref())?;
        if progress["done"].as_u64().unwrap_or(0) > 0 {
            break;
        }
        assert!(start.elapsed() < Duration::from_secs(8));
        std::thread::yield_now();
    }
    app.request("stop", &Value::Null, files.as_ref())?;
    assert_eq!(run.join().unwrap()?["stopped"], true);
    let next = Studio::new(&files.0)?;
    let p = next.request("recover", &Value::Null, files.as_ref())?;
    assert!(p["project"]["experts"][0]["remaining"].as_u64().unwrap() > 0);
    let final_state = next.request("resume", &json!({"id":1,"graph":blank()}), files.as_ref())?;
    assert_eq!(final_state["project"]["experts"][0]["epochs"], 160);
    assert_eq!(final_state["project"]["experts"][0]["remaining"], 0);
    Ok(())
}
