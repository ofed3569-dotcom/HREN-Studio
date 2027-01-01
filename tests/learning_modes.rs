// Copyright (c) 2026-2027 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

use anyhow::Result;
use hren_studio::{
    graph::Graph,
    studio::{Files, Studio},
};
use serde_json::{Value, json};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Sandbox(PathBuf);
impl Sandbox {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "hren-learning-{}-{}-{}",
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
    fn file(&self, extension: &str) -> PathBuf {
        self.0.join(format!("data.{extension}"))
    }
}
impl Files for Sandbox {
    fn choose(&self, ext: &str, _: bool) -> Option<PathBuf> {
        Some(self.file(ext))
    }
    fn choose_folder(&self) -> Option<PathBuf> {
        Some(self.0.join("images"))
    }
    fn choose_image(&self) -> Option<PathBuf> {
        Some(self.file("bmp"))
    }
}
impl Drop for Sandbox {
    fn drop(&mut self) {
        if self.0.parent() == Some(std::env::temp_dir().as_path())
            && self
                .0
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("hren-learning-")
        {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
fn config(epochs: usize) -> Value {
    json!({"epochs":epochs,"batch":8,"rate":0.01,"optimizer":"adam","accumulation":1,"checkpoint":0})
}
fn learning_device() -> String {
    std::env::var("HREN_LEARNING_TEST_DEVICE").unwrap_or_else(|_| "cpu".into())
}
fn empty_graph() -> Value {
    json!({"nodes":[],"edges":[]})
}

#[test]
fn unlabelled_series_validation_feedback_and_shared_goal() -> Result<()> {
    let device = learning_device();
    let files = Sandbox::new();
    let studio = Studio::new(&files.0)?;
    let call = |cmd: &str, args: Value| studio.request(cmd, &args, &files);
    call("new", json!({"name":"Self supervised signals"}))?;
    let observations = (0..=18)
        .map(|i| format!("{:.1}\n", -0.9f32 + i as f32 * 0.1))
        .collect::<String>();
    fs::write(files.file("csv"), format!("x\n{observations}"))?;
    let selected = call("csv", json!({"kind":"signal","source":"self-signal"}))?;
    assert_eq!(selected["rows"], 18);
    let request = json!({"graph":empty_graph(),"name":"Predict next sample","kind":"signal","source":"self-signal","profile":"custom","validationPercent":20,"seed":42,"config":config(60),"device":device});
    let estimate = call("estimate", request.clone())?;
    assert_eq!(estimate["validationSamples"], 4);
    assert_eq!(estimate["excludedSamples"], 1);
    assert_eq!(estimate["trainingSamples"], 13);
    let trained = call("add", request)?;
    assert_eq!(trained["training"]["device"], device);
    let expert = &trained["project"]["experts"][0];
    assert_eq!(expert["learning"]["validationSamples"], 4);
    assert_eq!(expert["learning"]["exposureComplete"], true);
    let history = expert["learning"]["history"].as_array().unwrap();
    assert!(history.len() >= 2);
    let initial = history[0]["validation"]["loss"].as_f64().unwrap();
    let final_loss = history.last().unwrap()["validation"]["loss"]
        .as_f64()
        .unwrap();
    assert!(initial.is_finite() && final_loss.is_finite());
    println!("series validation MSE first={initial:.6} final={final_loss:.6}");
    assert!(final_loss < initial, "validation did not improve");
    let graph = Graph::parallel(&[1]);
    fs::write(
        files.file("csv"),
        "in:x,out:x\n-0.35,-0.25\n0.15,0.25\n0.55,0.65\n",
    )?;
    let evaluation = call("evaluate", json!({"single":1,"demo":false}))?;
    assert_eq!(evaluation["task"], "signal");
    assert!(
        evaluation["systems"][0]["mae"]
            .as_f64()
            .unwrap()
            .is_finite()
    );
    let feedback = call(
        "train",
        json!({"graph":graph,"id":1,"source":"feedback","sample":{"text":"{\"x\":0.95}","label":"{\"x\":1.0}"},"profile":"custom","config":config(8),"seed":42,"device":device}),
    )?;
    assert_eq!(feedback["project"]["experts"][0]["samples"], 14);
    fs::write(files.file("csv"), "in:x,out:x\n0.95,1\n")?;
    assert_eq!(
        call("evaluate", json!({"single":1,"demo":false}))
            .unwrap_err()
            .to_string(),
        "eval_overlap"
    );
    fs::write(
        files.file("csv"),
        "in:x,out:x\n-0.8,0.2\n0,-0.1\n0.8,-0.4\n",
    )?;
    let goal = call(
        "trainGoal",
        json!({"graph":graph,"config":{"iterations":24,"step":0.05,"seed":9}}),
    )?;
    let report = &goal["training"];
    assert!(report["loss"].as_f64().unwrap() <= report["initial_loss"].as_f64().unwrap());
    assert!(report["accepted"].as_u64().unwrap() > 0);
    println!(
        "goal MSE {} -> {}, accepted {}",
        report["initial_loss"], report["loss"], report["accepted"]
    );
    call("save", json!({"graph":graph}))?;
    let before = call("predict", json!({"single":1,"text":"{\"x\":0.34}"}))?;
    let restarted = Studio::new(&files.0)?;
    restarted.request("open", &Value::Null, &files)?;
    let after = restarted.request(
        "predict",
        &json!({"single":1,"text":"{\"x\":0.34}"}),
        &files,
    )?;
    assert_eq!(before["result"]["values"], after["result"]["values"]);
    Ok(())
}

#[test]
fn corpus_and_video_subtitles_create_real_reply_training() -> Result<()> {
    let device = learning_device();
    let files = Sandbox::new();
    let studio = Studio::new(&files.0)?;
    let call = |cmd: &str, args: Value| studio.request(cmd, &args, &files);
    call("new", json!({"name":"Unlabelled domain text"}))?;
    let corpus = (0..12)
        .map(|n| {
            format!(
                "topic{n} alpha beta gamma delta epsilon zeta eta {}\n",
                "local expert learns signals ".repeat(4)
            )
        })
        .collect::<String>();
    fs::write(files.file("txt"), &corpus)?;
    let selected = call("csv", json!({"kind":"reply","source":"self-text"}))?;
    assert_eq!(selected["rows"], 12);
    let state = call(
        "add",
        json!({"graph":empty_graph(),"name":"Corpus expert","kind":"reply","source":"self-text","validationPercent":25,"profile":"custom","seed":3,"config":config(12),"device":device}),
    )?;
    assert_eq!(state["training"]["device"], device);
    let expert = &state["project"]["experts"][0];
    assert_eq!(expert["learning"]["validationSamples"], 3);
    let history = expert["learning"]["history"].as_array().unwrap();
    let metric = &history.last().unwrap()["validation"];
    assert!(metric["loss"].as_f64().unwrap().is_finite());
    assert!(metric["accuracy"].as_f64().is_some());
    println!(
        "corpus held-out next-token accuracy {}, loss {}",
        metric["accuracy"], metric["loss"]
    );
    fs::write(
        files.file("vtt"),
        format!("WEBVTT\n\n00:00:00.000 --> 00:00:20.000\n{corpus}\n"),
    )?;
    let captions = call("csv", json!({"kind":"reply","source":"self-vtt"}))?;
    assert!(captions["rows"].as_u64().unwrap() > 0);
    let other = call(
        "add",
        json!({"graph":empty_graph(),"name":"Caption expert","kind":"reply","source":"self-vtt","profile":"custom","seed":4,"config":config(3),"device":device}),
    )?;
    assert_eq!(
        other["project"]["experts"][1]["learning"]["source"],
        "self-vtt"
    );
    Ok(())
}

#[cfg(windows)]
fn bmp(path: &std::path::Path, base: [u8; 3]) -> Result<()> {
    let width = 12usize;
    let height = 12usize;
    let stride = (width * 3).div_ceil(4) * 4;
    let bytes = stride * height;
    let mut image = vec![0u8; 54 + bytes];
    image[0..2].copy_from_slice(b"BM");
    image[2..6].copy_from_slice(&((54 + bytes) as u32).to_le_bytes());
    image[10..14].copy_from_slice(&54u32.to_le_bytes());
    image[14..18].copy_from_slice(&40u32.to_le_bytes());
    image[18..22].copy_from_slice(&(width as u32).to_le_bytes());
    image[22..26].copy_from_slice(&(height as u32).to_le_bytes());
    image[26..28].copy_from_slice(&1u16.to_le_bytes());
    image[28..30].copy_from_slice(&24u16.to_le_bytes());
    image[34..38].copy_from_slice(&(bytes as u32).to_le_bytes());
    for y in 0..height {
        for x in 0..width {
            let at = 54 + y * stride + x * 3;
            image[at] = base[2].saturating_add((x + y) as u8);
            image[at + 1] = base[1].saturating_add(y as u8);
            image[at + 2] = base[0].saturating_add(x as u8);
        }
    }
    fs::write(path, image)?;
    Ok(())
}

#[cfg(windows)]
#[test]
fn actual_images_frames_and_class_folders_train_and_predict() -> Result<()> {
    let device = learning_device();
    let files = Sandbox::new();
    let folder = files.0.join("images");
    fs::create_dir(&folder)?;
    for i in 0..6 {
        bmp(
            &folder.join(format!("{i:02}.bmp")),
            [(i * 24) as u8, 30, 90],
        )?;
    }
    bmp(&files.file("bmp"), [42, 30, 90])?;
    let studio = Studio::new(&files.0)?;
    let call = |cmd: &str, args: Value| studio.request(cmd, &args, &files);
    call("new", json!({"name":"Visual experts"}))?;
    for (name, source, id) in [
        ("Masked centre", "self-images", 1),
        ("Next frame", "self-frames", 2),
    ] {
        let meta = call(
            "loadImages",
            json!({"kind":"signal","source":source,"seed":42}),
        )?;
        assert!(meta["rows"].as_u64().unwrap() > 0 && meta["groups"].as_u64().unwrap() >= 3);
        let learned = call(
            "add",
            json!({"graph":empty_graph(),"name":name,"kind":"signal","source":source,"validationPercent":20,"seed":42,"profile":"custom","config":config(5),"device":device}),
        )?;
        assert_eq!(learned["training"]["device"], device);
        let expert = &learned["project"]["experts"][(id - 1) as usize];
        assert!(expert["learning"]["validationSamples"].as_u64().unwrap() > 0);
        let input = call("imageInput", json!({"id":id}))?;
        let result = call("predict", json!({"single":id,"text":input["text"]}))?;
        assert!(
            result["result"]["values"]["r"]
                .as_f64()
                .unwrap()
                .is_finite()
        );
    }
    for (class, colors) in [
        ("warm", [[180, 10, 10], [190, 18, 14]]),
        ("cool", [[10, 18, 180], [14, 20, 190]]),
    ] {
        let class_folder = folder.join(class);
        fs::create_dir(&class_folder)?;
        for (i, color) in colors.into_iter().enumerate() {
            bmp(&class_folder.join(format!("{i}.bmp")), color)?;
        }
    }
    let meta = call(
        "loadImages",
        json!({"kind":"signal-classifier","source":"image-classes","seed":3}),
    )?;
    assert_eq!(meta["classes"].as_array().unwrap().len(), 2);
    call(
        "add",
        json!({"graph":empty_graph(),"name":"Image colors","kind":"signal-classifier","source":"image-classes","seed":3,"profile":"custom","config":config(32),"device":device}),
    )?;
    bmp(&files.file("bmp"), [12, 15, 200])?;
    let input = call("imageInput", json!({"id":3}))?;
    let result = call("predict", json!({"single":3,"text":input["text"]}))?;
    let scores = &result["result"]["values"];
    assert!(scores["cool"].as_f64().unwrap() > scores["warm"].as_f64().unwrap());
    // The independently fitted image expert exposes its actual class score
    // to another trained numerical expert in the same executable graph.
    fs::write(
        files.file("csv"),
        "in:cool,out:score\n0,0\n0.25,0.2\n0.5,0.4\n0.75,0.6\n1,0.8\n",
    )?;
    call("csv", json!({"kind":"signal","source":"csv"}))?;
    call(
        "add",
        json!({"graph":empty_graph(),"name":"Image assessment","kind":"signal","source":"csv","profile":"custom","config":config(60),"device":device}),
    )?;
    let graph = json!({"rounds":1,"nodes":[
        {"id":1,"kind":"input","x":0,"y":0},
        {"id":2,"kind":"expert","expert":3,"x":200,"y":0},
        {"id":3,"kind":"expert","expert":4,"x":400,"y":0},
        {"id":4,"kind":"output","x":600,"y":0}],
        "edges":[{"from":1,"to":2},{"from":2,"to":3},{"from":3,"to":4}]});
    let composed = call("predict", json!({"graph":graph,"text":input["text"]}))?;
    let standalone = call(
        "predict",
        json!({"single":4,"text":json!({"cool":scores["cool"]}).to_string()}),
    )?;
    assert!(
        (composed["result"]["values"]["score"].as_f64().unwrap()
            - standalone["result"]["values"]["score"].as_f64().unwrap())
        .abs()
            < 1e-6
    );
    assert!(
        composed["result"]["trace"]
            .as_array()
            .unwrap()
            .iter()
            .any(|step| step["expert"] == 3)
    );
    assert!(
        composed["result"]["trace"]
            .as_array()
            .unwrap()
            .iter()
            .any(|step| step["expert"] == 4)
    );
    Ok(())
}

#[cfg(windows)]
#[test]
#[ignore = "requires explicitly authorized network access"]
fn public_https_page_can_supply_self_supervised_rows() -> Result<()> {
    let files = Sandbox::new();
    let studio = Studio::new(&files.0)?;
    studio.request("new", &json!({"name":"Public page"}), &files)?;
    let result = studio.request(
        "loadUrl",
        &json!({"kind":"reply","url":"https://example.com/"}),
        &files,
    )?;
    assert_eq!(result["source"], "self-url");
    assert!(result["rows"].as_u64().unwrap() > 0);
    println!("public URL -> {} continuation rows", result["rows"]);
    Ok(())
}

#[cfg(windows)]
#[test]
#[ignore = "requires Windows Media Foundation and the local H.264 decoder"]
fn local_video_decodes_and_trains_actual_temporal_experts() -> Result<()> {
    let device = learning_device();
    let files = Sandbox::new();
    fs::copy(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("docs/media/demo.mp4"),
        files.file("mp4"),
    )?;
    let studio = Studio::new(&files.0)?;
    let call = |cmd: &str, args: Value| studio.request(cmd, &args, &files);
    call("new", json!({"name":"Actual local video"}))?;
    let meta = call("loadVideo", json!({"kind":"signal","seed":42}))?;
    assert!(meta["files"].as_u64().unwrap() >= 2);
    assert!(meta["rows"].as_u64().unwrap() > 0);
    let trained = call(
        "add",
        json!({"graph":empty_graph(),"name":"Video prediction","kind":"signal","source":"self-video","profile":"custom","validationPercent":20,"seed":42,"config":config(3),"device":device}),
    )?;
    assert_eq!(trained["training"]["device"], device);
    assert_eq!(
        trained["project"]["experts"][0]["learning"]["source"],
        "self-video"
    );
    assert!(
        trained["training"]["trainMetrics"]["loss"]
            .as_f64()
            .unwrap()
            .is_finite()
    );
    println!(
        "local video: {} frames, {} training pairs; loss {}",
        meta["files"], meta["rows"], trained["training"]["trainMetrics"]["loss"]
    );
    Ok(())
}
