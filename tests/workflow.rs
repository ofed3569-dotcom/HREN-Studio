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

#[test]
fn neural_mixture_updates_only_selected_experts_and_round_trips() -> Result<()> {
    let files = Temp::new();
    let app = Studio::new(&files.0)?;
    let call = |name: &str, v: Value| app.request(name, &v, &files);
    let initial = call("demo", Value::Null)?;
    let graph = Graph::parallel(&[3, 1]);
    let input = json!({"graph":graph});
    call("saveVariant", json!({"graph":graph,"name":"Mean"}))?;
    let result = call("trainMixture", input)?;
    let project = &result["project"];
    assert_eq!(project["mixture"]["experts"], json!([1, 3]));
    assert_eq!(project["experts"][1], initial["project"]["experts"][1]);
    assert_eq!(project["experts"][0]["epochs"], 20);
    assert_eq!(project["experts"][2]["epochs"], 20);
    let g = &project["graph"];
    let question = "My package is late";
    let query = json!({"graph":g,"text":question});
    let pred = call("predict", query.clone())?;
    let result = &pred["result"];
    assert_eq!(result["active"], result["total"]);
    assert_eq!(
        result["total"].as_u64().unwrap(),
        8323 + 16515 + project["mixture"]["params"].as_u64().unwrap()
    );
    call("save", json!({"graph":g}))?;
    let p = Project::load(&files.choose("hren", false).unwrap())?;
    let m = p.mixture.as_ref().unwrap();
    let (distribution, weights) = hren_studio::network::mixture::predict(
        &m.gate,
        &[&p.experts[0].model, &p.experts[2].model],
        question,
    )?;
    for (got, value) in result["probabilities"]
        .as_array()
        .unwrap()
        .iter()
        .zip(distribution)
    {
        assert!((got.as_f64().unwrap() - f64::from(value)).abs() < 1e-6);
    }
    for step in result["trace"].as_array().unwrap() {
        if let Some(id) = step["expert"].as_u64() {
            assert_eq!(step["weight"], json!(weights[usize::from(id == 3)]));
        }
    }
    assert!(p.graph.run(&p.experts, question).is_err());
    let restored = Studio::new(&files.0)?;
    let recovered = restored.request("open", &Value::Null, &files)?;
    assert_eq!(recovered["project"]["variants"][0]["name"], "Mean");
    let again = restored.request("predict", &query, &files)?;
    assert_eq!(again["result"]["probabilities"], result["probabilities"]);
    let mut invalid = p.clone();
    invalid.mixture.as_mut().unwrap().experts.reverse();
    assert!(invalid.validate().is_err());
    call("saveVariant", json!({"name":"Gate","graph":g}))?;
    let before = call("state", Value::Null)?;
    assert!(call("trainMixture", json!({"graph":Graph::parallel(&[2,3])})).is_err());
    assert_eq!(call("state", Value::Null)?, before);
    let removed = call("remove", json!({"graph":g,"id":1}))?;
    assert_eq!(removed["project"]["variants"], json!([]));
    assert!(removed["project"]["mixture"].is_null());
    Ok(())
}

#[test]
fn variants_evaluate_the_same_rows_without_mutating_the_project() -> Result<()> {
    let files = Temp::new();
    let app = Studio::new(&files.0)?;
    let call = |name: &str, v: Value| app.request(name, &v, &files);
    let demo = call("demo", Value::Null)?;
    let graph = &demo["project"]["graph"];
    let variant = Graph::parallel(&[2]);
    for i in 0..6 {
        let saved = call(
            "saveVariant",
            json!({"graph":variant,"name":format!("Test {i}")}),
        )?;
        assert_eq!(saved.as_array().unwrap().len(), i + 1);
    }
    assert!(call("saveVariant", json!({"name":"Too many","graph":variant})).is_err());
    let edited = call(
        "saveVariant",
        json!({"name":" Test 0 ","graph":Graph::parallel(&[1])}),
    )?;
    assert_eq!(edited.as_array().unwrap().len(), 6);
    assert_eq!(edited[0]["graph"], json!(Graph::parallel(&[1])));
    call("removeVariant", json!({"name":"Test 5"}))?;
    let before = call("state", Value::Null)?;
    let data = call("evaluate", json!({"graph":graph,"demo":true}))?;
    assert_eq!(data["systems"].as_array().unwrap().len(), 6);
    for system in data["systems"].as_array().unwrap() {
        assert_eq!(system["total"], 24);
        assert!(
            system["macroF1"]
                .as_f64()
                .is_some_and(|x| (0.0..=1.0).contains(&x))
        );
        for row in system["matrix"].as_array().unwrap() {
            assert_eq!(
                row.as_array()
                    .unwrap()
                    .iter()
                    .map(|n| n.as_u64().unwrap())
                    .sum::<u64>(),
                8
            );
        }
    }
    let file = files.choose("csv", false).unwrap();
    for (row, error) in [
        ("  Where is my ORDER  ,Delivery", "eval_overlap"),
        ("One,Billing", "eval_duplicate"),
    ] {
        fs::write(
            &file,
            format!("text,label\nOne,Billing\nTwo,Delivery\nThree,Returns\n{row}\n"),
        )?;
        assert_eq!(
            call("evaluate", json!({"graph":graph}))
                .unwrap_err()
                .to_string(),
            error
        );
    }
    assert_eq!(call("state", Value::Null)?, before);
    Ok(())
}

#[test]
fn independent_checkpoints_survive_same_project_name_and_allow_selective_removal() -> Result<()> {
    let files = Temp::new();
    let app = Studio::new(&files.0)?;
    let call = |name: &str, v: Value| app.request(name, &v, &files);
    let mut cfg = config(2);
    cfg["checkpoint"] = json!(1);
    for name in ["First", "Second"] {
        call("new", json!({"name":"Same: project"}))?;
        call(
            "add",
            json!({"name":name,"kind":"word","source":"example","graph":blank(),"config":cfg}),
        )?;
    }
    let slots = call("state", Value::Null)?["checkpoints"].clone();
    assert_eq!(slots.as_array().unwrap().len(), 2);
    let first = call("recover", json!({"slot":slots[1]["id"]}))?;
    assert_eq!(first["project"]["experts"][0]["name"], "First");
    assert_eq!(first["saved"], false);
    assert!(call("dropCheckpoint", json!({"slot":"../unrelated"})).is_err());
    let left = call("dropCheckpoint", json!({"slot":slots[1]["id"]}))?;
    assert_eq!(left.as_array().unwrap().len(), 1);
    let restarted = Studio::new(&files.0)?;
    let restored = restarted.request("recover", &Value::Null, &files)?;
    assert_eq!(restored["project"]["experts"][0]["name"], "Second");
    Ok(())
}

#[test]
fn old_project_without_optional_fields_still_loads() -> Result<()> {
    let f = Temp::new();
    let path = f.choose("hren", false).unwrap();
    fs::write(
        &path,
        r#"{"format":1,"name":"Previous","experts":[],"graph":{"nodes":[],"edges":[]}}"#,
    )?;
    let p = Project::load(&path)?;
    assert!(p.mixture.is_none() && p.variants.is_empty());
    p.save(&f.0.join("checkpoint.hren"))?;
    let app = Studio::new(&f.0)?;
    assert_eq!(
        app.request("recover", &Value::Null, &f)?["project"]["name"],
        "Previous"
    );
    Ok(())
}

#[test]
fn local_help_desk_replies_follow_the_graph_and_reuse_the_generator() -> Result<()> {
    let f = Temp::new();
    let app = Studio::new(&f.0)?;
    let p = app.request("demo", &Value::Null, &f)?;
    let ask = |text: &str, ru: bool| {
        app.request(
            "reply",
            &json!({"graph":p["project"]["graph"],"text":text,"ru":ru}),
            &f,
        )
    };
    let a = ask("Please send my invoice", false)?;
    assert_eq!(a["cold"], true);
    assert_eq!(a["class"], "Billing");
    assert!(a["text"].as_str().unwrap().contains("invoice"));
    assert_eq!(a["result"]["active"], 33161);
    let b = ask("Когда придёт моя посылка", true)?;
    assert_eq!(b["cold"], false);
    assert_eq!(b["class"], "Delivery");
    assert!(b["text"].as_str().unwrap().contains("доставки"));
    assert!(b["generator_params"].as_u64().unwrap() > 0);
    assert_eq!(
        p["project"],
        app.request("state", &Value::Null, &f)?["project"]
    );
    Ok(())
}

#[test]
fn invalid_device_does_not_change_the_current_session() -> Result<()> {
    let files = Temp::new();
    let studio = Studio::new(&files.0)?;
    let old = studio.request("demo", &json!({"device":"auto"}), &files)?;
    assert_eq!(old["training"]["device"], "cpu");
    assert_eq!(
        studio
            .request("demo", &json!({"device":"invalid"}), &files)
            .unwrap_err()
            .to_string(),
        "device"
    );
    assert_eq!(
        studio.request("state", &json!({}), &files)?["project"],
        old["project"]
    );
    if studio.request("hardware", &Value::Null, &files)?["hardware"]["trainingGpu"].is_null() {
        assert!(
            studio
                .request("demo", &json!({"device":"gpu"}), &files)
                .is_err()
        );
    }
    Ok(())
}

#[cfg(windows)]
#[test]
#[ignore = "requires a physical Direct3D 11 GPU"]
fn hardware_gpu_demo_joint_training_and_reopen() -> Result<()> {
    let mut baseline = Vec::new();
    for device in ["cpu", "gpu"] {
        let files = Temp::new();
        let studio = Studio::new(&files.0)?;
        let request = |cmd: &str, v: Value| studio.request(cmd, &v, &files);
        let demo = request("demo", json!({"device":device}))?;
        let initial = &demo["project"]["graph"];
        let joint = request("trainMixture", json!({"graph":initial,"device":device}))?;
        for (i, p) in [&demo, &joint].iter().enumerate() {
            assert_eq!(p["training"]["device"], device);
            let graph = &p["project"]["graph"];
            // Evaluate the final graph below. The initial result describes independent training.
            println!("stage {i}: {}", p["training"]);
            if i == 0 {
                continue;
            }
            let test = request("evaluate", json!({"graph":graph,"demo":true}))?;
            let metrics = &test["systems"][0];
            println!(
                "{device} {}/24, F1 {}",
                metrics["correct"], metrics["macroF1"]
            );
            assert!(metrics["correct"].as_u64().unwrap() >= 20);
            for (j, text) in [
                "Please send my invoice",
                "Where is my delivery?",
                "Как обменять товар?",
            ]
            .iter()
            .enumerate()
            {
                let prediction = request("predict", json!({"graph":graph,"text":text}))?;
                let scores: Vec<f32> =
                    serde_json::from_value(prediction["result"]["probabilities"].clone())?;
                if device == "cpu" {
                    baseline.push(scores)
                } else {
                    assert!(
                        scores
                            .iter()
                            .zip(&baseline[j])
                            .all(|(a, b)| (a - b).abs() < 0.001)
                    );
                }
            }
            request("save", json!({"graph":graph}))?;
            let restored = Studio::new(&files.0)?;
            let reopened = restored.request("open", &json!({}), &files)?;
            assert_eq!(reopened["project"], p["project"]);
            let continue_cpu = restored.request(
                "train",
                &json!({"graph":graph,"id":1,"device":"cpu","source":"current","config":config(1)}),
                &files,
            )?;
            assert_eq!(continue_cpu["training"]["device"], "cpu");
        }
    }
    Ok(())
}

#[test]
fn feedback_network_runs_independent_experts_and_preserves_weights() -> Result<()> {
    let dir = Temp::new();
    let studio = Studio::new(&dir.0)?;
    let call = |command: &str, args: Value| studio.request(command, &args, &dir);
    let demo = call("demo", json!({"scenario":"network","device":"cpu"}))?;
    let graph = demo["project"]["graph"].clone();
    assert_eq!(demo["project"]["experts"].as_array().unwrap().len(), 4);
    assert_eq!(demo["training"]["done"], demo["training"]["total"]);
    let query = demo["project"]["exampleInput"].as_str().unwrap();
    let result = call("predict", json!({"graph":graph,"text":query}))?;
    assert_eq!(result["result"]["rounds"], 6);
    let trace = result["result"]["trace"].as_array().unwrap();
    let round_node = |round, id| {
        trace
            .iter()
            .find(|step| step["round"] == round && step["id"] == id)
            .unwrap()
    };
    assert_eq!(round_node(1, 5)["values"]["cooling"], 0.);
    for round in 2..=6 {
        assert_eq!(
            round_node(round, 5)["values"]["cooling"],
            round_node(round - 1, 4)["values"]["cooling"]
        );
    }
    let output = result["result"]["values"].clone();
    let fields = output.as_object().unwrap();
    assert_eq!(fields.keys().collect::<Vec<_>>(), ["margin", "risk"]);
    assert_eq!(result["result"]["active"], result["result"]["total"]);
    let mut shorter = graph.clone();
    shorter["rounds"] = json!(2);
    call("saveVariant", json!({"graph":shorter,"name":"Two rounds"}))?;
    let short = call("predict", json!({"graph":shorter,"text":query}))?;
    assert_eq!(short["result"]["rounds"], 2);
    assert!(
        (output["risk"].as_f64().unwrap() - short["result"]["values"]["risk"].as_f64().unwrap())
            .abs()
            > 0.0001
    );
    let evaluation = call("evaluate", json!({"graph":graph,"demo":true}))?;
    assert_eq!(evaluation["task"], "signal");
    assert_eq!(evaluation["systems"].as_array().unwrap().len(), 2);
    assert_eq!(evaluation["systems"][0]["total"], 24);
    let mae = evaluation["systems"][0]["mae"].as_f64().unwrap();
    eprintln!(
        "CPU feedback demo (ms={}): output={output}, test MAE={mae}, RMSE={}",
        demo["training"]["elapsed"].as_f64().unwrap() * 1000.,
        evaluation["systems"][0]["rmse"]
    );
    assert!(mae < 0.08, "held-out network MAE {mae}");

    // The full graph rejects the combinational cycle if the delay is removed.
    let mut bad = graph.clone();
    bad["nodes"]
        .as_array_mut()
        .unwrap()
        .retain(|n| n["id"] != 5);
    bad["edges"]
        .as_array_mut()
        .unwrap()
        .retain(|e| e["from"] != 5 && e["to"] != 5);
    bad["edges"]
        .as_array_mut()
        .unwrap()
        .push(json!({"from":6,"to":4,"port":0}));
    assert!(call("validate", json!({"graph":bad})).is_err());

    // Adding another independently trained expert changes neither other
    // models nor the currently executing graph. The exported bytes prove it.
    call("export", json!({"id":1}))?;
    let first = fs::read(dir.choose("expert", false).unwrap())?;
    let add = call(
        "add",
        json!({"graph":graph,"name":"Extra specialist","kind":"signal-classifier",
        "width":64,"source":"example","config":config(10),"device":"cpu"}),
    )?;
    assert_eq!(add["project"]["experts"][4]["width"], 64);
    call("export", json!({"id":1}))?;
    assert_eq!(first, fs::read(dir.choose("expert", false).unwrap())?);
    call("save", json!({"graph":graph}))?;
    let reopened = Studio::new(&dir.0)?;
    let loaded = reopened.request("open", &json!({}), &dir)?;
    assert_eq!(
        loaded["project"]["exampleInput"],
        demo["project"]["exampleInput"]
    );
    let again = reopened.request("predict", &json!({"graph":graph,"text":query}), &dir)?;
    assert_eq!(again["result"]["values"], output);
    Ok(())
}

#[test]
fn independently_imported_csv_experts_exchange_actual_named_values() -> Result<()> {
    let dir = Temp::new();
    let studio = Studio::new(&dir.0)?;
    let call = |command: &str, args: Value| studio.request(command, &args, &dir);
    call("new", json!({"name":"Mixed expert task"}))?;
    let file = dir.choose("csv", false).unwrap();
    fs::write(
        &file,
        "text,label\nurgent please,alert\nemergency now,alert\nurgent emergency,alert\nnormal task,normal\nregular task,normal\nnormal regular,normal\n",
    )?;
    call("csv", json!({"kind":"hybrid"}))?;
    call(
        "add",
        json!({"graph":blank(),"name":"Urgency","kind":"hybrid","width":32,"source":"csv","config":config(40),"device":"cpu"}),
    )?;
    fs::write(
        &file,
        "in:alert,out:risk\n0,0\n0.25,0.2\n0.5,0.4\n0.75,0.6\n1,0.8\n",
    )?;
    call("csv", json!({"kind":"signal"}))?;
    call(
        "add",
        json!({"graph":blank(),"name":"Risk","kind":"signal","width":64,"source":"csv","config":config(100),"device":"cpu"}),
    )?;
    let graph = json!({"rounds":1,"nodes":[
        {"id":1,"kind":"input","x":0,"y":0},
        {"id":2,"kind":"expert","expert":1,"x":200,"y":0},
        {"id":3,"kind":"expert","expert":2,"x":400,"y":0},
        {"id":4,"kind":"output","x":600,"y":0}
    ],"edges":[{"from":1,"to":2},{"from":2,"to":3},{"from":3,"to":4}]});
    let high = call("predict", json!({"graph":graph,"text":"urgent now"}))?;
    let low = call("predict", json!({"graph":graph,"text":"regular normal"}))?;
    let risk = |p: &Value| p["result"]["values"]["risk"].as_f64().unwrap();
    assert!(
        risk(&high) > risk(&low) + 0.4,
        "actual risk high={} low={}",
        risk(&high),
        risk(&low)
    );
    let first = high["result"]["trace"]
        .as_array()
        .unwrap()
        .iter()
        .find(|s| s["expert"] == 1)
        .unwrap();
    let signal = first["values"]["alert"].as_f64().unwrap();
    let standalone = call(
        "predict",
        json!({"single":2,"text":json!({"alert":signal}).to_string()}),
    )?;
    assert!((risk(&high) - risk(&standalone)).abs() < 1e-6);
    // A numeric expert cannot be fed raw text in place of its required signal.
    let mut bypass = graph.clone();
    bypass["nodes"]
        .as_array_mut()
        .unwrap()
        .retain(|n| n["id"] != 2);
    bypass["edges"] = json!([{"from":1,"to":3},{"from":3,"to":4}]);
    assert!(call("predict", json!({"graph":bypass,"text":"urgent now"})).is_err());
    // Changing the selected CSV format is caught before any model changes.
    let state = call("state", Value::Null)?;
    call("csv", json!({"kind":"signal"}))?;
    assert!(call("add",json!({"graph":graph,"name":"Wrong format","kind":"reply","source":"csv","config":config(1)})).is_err());
    assert_eq!(call("state", Value::Null)?["project"], state["project"]);
    Ok(())
}

fn adaptive_architecture_workflow(device: &str) -> Result<(f64, f64, usize)> {
    let dir = Temp::new();
    let studio = Studio::new(&dir.0)?;
    let call = |command: &str, args: Value| studio.request(command, &args, &dir);
    call("new", json!({"name":"Adaptive architectures"}))?;
    let file = dir.choose("csv", false).unwrap();
    fs::write(
        &file,
        "in:x,in:y,out:z\n-1,-1,-0.6\n-1,0,-0.4\n0,-1,-0.2\n0,0,0\n0,1,0.2\n1,0,0.4\n1,1,0.6\n0.5,-0.5,0.1\n",
    )?;
    call("csv", json!({"kind":"signal"}))?;
    let architecture = json!({"family":"dense","activation":"tanh","layers":[512,512]});
    let cfg =
        json!({"epochs":3,"rate":0.01,"batch":4,"accumulation":1,"optimizer":"sgd","checkpoint":0});
    let request = json!({"graph":blank(),"name":"Wide dense","kind":"signal","source":"csv",
        "architecture":architecture,"config":cfg,"device":device});
    let before = call("state", Value::Null)?;
    let estimate = call("estimate", request.clone())?;
    let params = (2 + 1) * 512 + (512 + 1) * 512 + (512 + 1);
    assert_eq!(estimate["params"], params);
    assert_eq!(estimate["modelBytes"], 12 * params);
    assert_eq!(estimate["work"], params * 8);
    assert_eq!(estimate["architecture"], architecture);
    assert_eq!(estimate["fits"], true);
    assert!(estimate["suggested"].is_object());
    assert_eq!(call("state", Value::Null)?["project"], before["project"]);
    let mut invalid = request.clone();
    invalid["architecture"] = json!({"family":"residual","activation":"relu","layers":[512,256]});
    assert!(call("estimate", invalid.clone()).is_err());
    assert!(call("add", invalid).is_err());
    let mut too_large = request.clone();
    too_large["architecture"]["layers"] = json!([32768, 32768]);
    assert!(call("add", too_large).is_err());
    assert_eq!(call("state", Value::Null)?["project"], before["project"]);
    let first = call("add", request)?;
    assert_eq!(first["project"]["experts"][0]["architecture"], architecture);
    assert_eq!(first["project"]["experts"][0]["params"], params);
    assert_eq!(first["project"]["experts"][0]["epochs"], 3);
    assert_eq!(first["training"]["device"], device);
    assert!(
        first["project"]["experts"][0]["loss"]
            .as_f64()
            .unwrap()
            .is_finite()
    );
    call("export", json!({"id":1}))?;
    let exported = fs::read(dir.choose("expert", false).unwrap())?;
    let model: Value = serde_json::from_slice(&exported)?;
    assert!(model["weights"].as_str().unwrap().starts_with("f32le:"));

    fs::write(
        &file,
        "in:z,out:risk\n-1,-0.7\n-0.6,-0.42\n0,0\n0.6,0.42\n1,0.7\n",
    )?;
    call("csv", json!({"kind":"signal"}))?;
    let residual = json!({"family":"residual","activation":"leaky_relu","layers":[384,384]});
    let other = call(
        "add",
        json!({"graph":blank(),"name":"Wide residual","kind":"signal","source":"csv",
        "architecture":residual,"config":cfg,"device":device}),
    )?;
    assert_eq!(other["project"]["experts"][1]["architecture"], residual);
    assert_eq!(other["training"]["device"], device);
    call("export", json!({"id":1}))?;
    assert_eq!(exported, fs::read(dir.choose("expert", false).unwrap())?);
    let graph = json!({"nodes":[
        {"id":1,"kind":"input","x":0,"y":0},
        {"id":2,"kind":"expert","expert":1,"x":200,"y":0},
        {"id":3,"kind":"expert","expert":2,"x":400,"y":0},
        {"id":4,"kind":"output","x":600,"y":0}
    ],"edges":[{"from":1,"to":2},{"from":2,"to":3},{"from":3,"to":4}],"rounds":1});
    let query = json!({"x":0.5,"y":0.4}).to_string();
    let result = call("predict", json!({"graph":graph,"text":query}))?;
    let trace = result["result"]["trace"].as_array().unwrap();
    let z = trace.iter().find(|step| step["expert"] == 1).unwrap()["values"]["z"]
        .as_f64()
        .unwrap();
    let risk = result["result"]["values"]["risk"].as_f64().unwrap();
    assert!(z.is_finite() && risk.is_finite());
    let isolated = call(
        "predict",
        json!({"single":2,"text":json!({"z":z}).to_string()}),
    )?;
    assert!((risk - isolated["result"]["values"]["risk"].as_f64().unwrap()).abs() < 1e-6);
    let unchanged = call("state", Value::Null)?;
    let changed = call(
        "train",
        json!({"graph":graph,"id":1,"source":"current","architecture":residual,
        "config":cfg,"device":device}),
    )
    .unwrap_err();
    assert_eq!(changed.to_string(), "architecture_fixed");
    assert_eq!(call("state", Value::Null)?["project"], unchanged["project"]);
    call("save", json!({"graph":graph}))?;
    let reopened = Studio::new(&dir.0)?;
    let loaded = reopened.request("open", &json!({}), &dir)?;
    assert_eq!(
        loaded["project"]["experts"][0]["architecture"],
        architecture
    );
    assert_eq!(loaded["project"]["experts"][1]["architecture"], residual);
    let repeat = reopened.request("predict", &json!({"graph":graph,"text":query}), &dir)?;
    assert_eq!(repeat["result"]["values"], result["result"]["values"]);
    eprintln!(
        "adaptive {device}: dense params={params}, dense training ms={}, residual training ms={}, z={z}, risk={risk}",
        first["training"]["elapsed"].as_f64().unwrap() * 1000.,
        other["training"]["elapsed"].as_f64().unwrap() * 1000.
    );
    Ok((z, risk, params))
}

#[test]
fn selected_large_architectures_train_save_and_compose() -> Result<()> {
    adaptive_architecture_workflow("cpu")?;
    Ok(())
}

#[cfg(windows)]
#[test]
#[ignore = "requires physical DirectCompute hardware"]
fn hardware_adaptive_architectures_train_and_compose() -> Result<()> {
    let cpu = adaptive_architecture_workflow("cpu")?;
    let gpu = adaptive_architecture_workflow("gpu")?;
    assert_eq!(cpu.2, gpu.2);
    assert!(
        (cpu.0 - gpu.0).abs() < 2e-4 && (cpu.1 - gpu.1).abs() < 2e-4,
        "CPU {cpu:?}, GPU {gpu:?}"
    );
    Ok(())
}

#[test]
#[ignore = "set HREN_LEGACY_PROJECT to a project saved by Studio 0.2.0"]
fn reopen_legacy_release_project_without_changing_weights() -> Result<()> {
    let path = PathBuf::from(std::env::var_os("HREN_LEGACY_PROJECT").expect("legacy project path"));
    let old: Value = serde_json::from_reader(fs::File::open(&path)?)?;
    let project = Project::load(&path)?;
    assert_eq!(
        project.experts.len(),
        old["experts"].as_array().unwrap().len()
    );
    for (expert, saved) in project
        .experts
        .iter()
        .zip(old["experts"].as_array().unwrap())
    {
        // Compare the on-disk JSON encoding. to_value widens f32 to f64
        // and would compare a binary float expansion with a short decimal.
        let actual: Value = serde_json::from_slice(&serde_json::to_vec(&expert.model)?)?;
        assert!(
            actual == saved["model"],
            "legacy expert {} changed",
            expert.id
        );
    }
    let result = project.graph.run_with(
        &project.experts,
        "Where is my delivery?",
        project.mixture.as_ref(),
    )?;
    let dir = Temp::new();
    let saved = dir.0.join("converted.hren");
    project.save(&saved)?;
    let loaded = Project::load(&saved)?;
    let again = loaded.graph.run_with(
        &loaded.experts,
        "Where is my delivery?",
        loaded.mixture.as_ref(),
    )?;
    assert_eq!(result.probabilities, again.probabilities);
    Ok(())
}

#[test]
fn independently_trained_text_experts_pass_generated_text_to_next_node() -> Result<()> {
    let dir = Temp::new();
    let studio = Studio::new(&dir.0)?;
    let call = |command: &str, args: Value| studio.request(command, &args, &dir);
    let project = call("demo", json!({"scenario":"text-flow","device":"cpu"}))?;
    let graph = project["project"]["graph"].clone();
    let result = call("predict", json!({"graph":graph,"text":"urgent package"}))?;
    let trace = result["result"]["trace"].as_array().unwrap();
    let intent = trace.iter().find(|s| s["expert"] == 1).unwrap()["text"]
        .as_str()
        .unwrap();
    let response = result["result"]["text"].as_str().unwrap();
    let standalone = call("predict", json!({"single":2,"text":intent}))?;
    assert_eq!(standalone["result"]["text"], response);
    assert_eq!(intent, "delivery");
    assert_eq!(response, "check tracking");
    let other = call("predict", json!({"graph":graph,"text":"payment invoice"}))?;
    assert_eq!(other["result"]["text"], "review invoice");
    let mut bounded = graph.clone();
    bounded["reply_tokens"] = json!(1);
    let short = call("predict", json!({"graph":bounded,"text":"urgent package"}))?;
    assert_eq!(short["result"]["text"], "check");
    bounded["reply_tokens"] = json!(65);
    assert!(call("validate", json!({"graph":bounded})).is_err());
    let evaluation = call("evaluate", json!({"graph":graph,"demo":true}))?;
    assert_eq!(evaluation["task"], "reply");
    let correct = evaluation["systems"][0]["correct"].as_u64().unwrap();
    eprintln!(
        "CPU text experts ms={}, held-out {correct}/9",
        project["training"]["elapsed"].as_f64().unwrap() * 1000.
    );
    assert!(correct >= 7, "held-out {correct}/9");
    call("save", json!({"graph":graph}))?;
    let reopened = Studio::new(&dir.0)?;
    reopened.request("open", &json!({}), &dir)?;
    let repeat = reopened.request(
        "predict",
        &json!({"graph":graph,"text":"urgent package"}),
        &dir,
    )?;
    assert_eq!(repeat["result"]["text"], response);
    Ok(())
}

#[cfg(windows)]
#[test]
#[ignore = "requires a physical Direct3D 11 GPU"]
fn hardware_gpu_composable_experts_and_feedback() -> Result<()> {
    for scenario in ["network", "text-flow"] {
        let mut baseline: Option<Value> = None;
        for device in ["cpu", "gpu"] {
            let dir = Temp::new();
            let studio = Studio::new(&dir.0)?;
            let call = |command: &str, args: Value| studio.request(command, &args, &dir);
            let demo = call("demo", json!({"scenario":scenario,"device":device}))?;
            assert_eq!(demo["training"]["device"], device);
            let graph = demo["project"]["graph"].clone();
            let result = call(
                "predict",
                json!({"graph":graph,"text":demo["project"]["exampleInput"]}),
            )?;
            let evaluation = call("evaluate", json!({"graph":graph,"demo":true}))?;
            println!(
                "{scenario} {device}: training={}, result={}, evaluation={}",
                demo["training"],
                if scenario == "network" {
                    &result["result"]["values"]
                } else {
                    &result["result"]["text"]
                },
                evaluation["systems"][0]
            );
            if scenario == "network" {
                assert!(evaluation["systems"][0]["mae"].as_f64().unwrap() < 0.08);
                let actual = &result["result"]["values"];
                if let Some(cpu) = &baseline {
                    for (key, value) in cpu.as_object().unwrap() {
                        assert!(
                            (value.as_f64().unwrap() - actual[key].as_f64().unwrap()).abs() < 0.003
                        );
                    }
                } else {
                    baseline = Some(actual.clone());
                }
            } else {
                assert_eq!(result["result"]["text"], "check tracking");
                assert!(evaluation["systems"][0]["correct"].as_u64().unwrap() >= 7);
            }
            call("save", json!({"graph":graph}))?;
            let reopened = Studio::new(&dir.0)?;
            reopened.request("open", &json!({}), &dir)?;
            // Switch the first expert to CPU continuation without touching others.
            let trained = reopened.request(
                "train",
                &json!({"graph":graph,"id":1,"device":"cpu","source":"current","config":config(1)}),
                &dir,
            )?;
            assert_eq!(trained["training"]["device"], "cpu");
            assert_eq!(
                trained["project"]["experts"][1],
                demo["project"]["experts"][1]
            );
        }
    }
    Ok(())
}
