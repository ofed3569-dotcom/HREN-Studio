// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

use anyhow::{Result, bail, ensure};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Sender},
    },
    thread,
    time::Duration,
};

const TIMEOUT: Duration = Duration::from_secs(900);
const MAX_REPLY: usize = 1024 * 1024;
const POLICY: usize = 5;
const CYCLES: usize = 4;

#[derive(PartialEq, Eq)]
struct Location {
    executable: PathBuf,
    reference: PathBuf,
    cublas: Option<PathBuf>,
}

fn local_absolute(path: &Path) -> bool {
    #[cfg(windows)]
    {
        use std::path::{Component, Prefix};
        path.is_absolute()
            && matches!(path.components().next(), Some(Component::Prefix(prefix))
                if matches!(prefix.kind(), Prefix::Disk(_) | Prefix::VerbatimDisk(_)))
    }
    #[cfg(not(windows))]
    {
        path.is_absolute()
    }
}

fn configured_path(name: &str, directory: bool) -> Option<PathBuf> {
    let path = PathBuf::from(env::var_os(name)?);
    if !local_absolute(&path) {
        return None;
    }
    let path = fs::canonicalize(path).ok()?;
    if !local_absolute(&path) {
        return None;
    }
    let metadata = fs::metadata(&path).ok()?;
    if (directory && metadata.is_dir()) || (!directory && metadata.is_file()) {
        Some(path)
    } else {
        None
    }
}

fn configured_file(name: &str, extension: &str) -> Option<PathBuf> {
    let path = configured_path(name, false)?;
    let valid_extension = path
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.eq_ignore_ascii_case(extension));
    valid_extension.then_some(path)
}

impl Location {
    fn find(cuda: bool) -> Result<Self> {
        let executable = configured_file("HREN_NATIVE_EXE", "exe")
            .ok_or_else(|| anyhow::anyhow!("Configure a local worker with HREN_NATIVE_EXE."))?;
        let reference = configured_path("HREN_REFERENCE_DIR", true).ok_or_else(|| {
            anyhow::anyhow!("Configure local model files with HREN_REFERENCE_DIR.")
        })?;
        let cublas = if cuda {
            Some(configured_file("HREN_CUBLAS_DLL", "dll").ok_or_else(|| {
                anyhow::anyhow!("CUDA requires a local HREN_CUBLAS_DLL configuration.")
            })?)
        } else {
            None
        };
        Ok(Self {
            executable,
            reference,
            cublas,
        })
    }
}

#[derive(Default)]
pub struct Runner {
    worker: Mutex<Option<Worker>>,
    loaded: AtomicBool,
}

struct Work {
    request: Vec<u8>,
    reply: Sender<Result<Vec<u8>>>,
}

struct Worker {
    location: Location,
    child: Child,
    send: Sender<Work>,
    healthy: bool,
}

fn terminate(child: &mut Child) -> Result<()> {
    if matches!(child.try_wait(), Ok(Some(_))) {
        return Ok(());
    }
    if child.kill().is_err() && !matches!(child.try_wait(), Ok(Some(_))) {
        bail!("The local worker could not be stopped.");
    }
    child
        .wait()
        .map_err(|_| anyhow::anyhow!("The local worker could not be reaped."))?;
    Ok(())
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = terminate(&mut self.child);
    }
}

fn exchange(input: &mut impl Write, output: &mut impl BufRead, request: &[u8]) -> Result<Vec<u8>> {
    input
        .write_all(request)
        .and_then(|_| input.write_all(b"\n"))
        .and_then(|_| input.flush())
        .map_err(|_| anyhow::anyhow!("The local worker could not receive the request."))?;
    let mut line = Vec::new();
    output
        .take((MAX_REPLY + 1) as u64)
        .read_until(b'\n', &mut line)
        .map_err(|_| anyhow::anyhow!("The local worker could not return a response."))?;
    ensure!(
        line.len() <= MAX_REPLY && line.ends_with(b"\n"),
        "The local worker returned an incomplete or oversized response."
    );
    Ok(line)
}

impl Worker {
    fn start(location: Location) -> Result<Self> {
        let directory = location
            .executable
            .parent()
            .ok_or_else(|| anyhow::anyhow!("The local worker configuration is invalid."))?;
        let mut command = Command::new(&location.executable);
        command
            .current_dir(directory)
            .env_clear()
            .env("RAYON_NUM_THREADS", "3");
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
            if let Some(root) = env::var_os("SystemRoot") {
                let system = PathBuf::from(&root).join("System32");
                command.env("SystemRoot", root).env("PATH", system);
            }
        }
        command.arg("studio-worker").arg(&location.reference);
        if let Some(path) = &location.cublas {
            command.arg(path);
        }
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| anyhow::anyhow!("The local worker could not be started."))?;
        let (Some(mut input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            terminate(&mut child)?;
            bail!("The local worker pipes could not be opened.");
        };
        let (send, receive) = mpsc::channel::<Work>();
        // All pipe I/O runs off the calling thread, including writes that may block during startup.
        let spawned = thread::Builder::new()
            .name("local-worker-io".into())
            .spawn(move || {
                let mut output = BufReader::new(output);
                while let Ok(work) = receive.recv() {
                    let response = exchange(&mut input, &mut output, &work.request);
                    let failed = response.is_err();
                    if work.reply.send(response).is_err() || failed {
                        break;
                    }
                }
            });
        if spawned.is_err() {
            terminate(&mut child)?;
            bail!("The local worker I/O could not be started.");
        }
        Ok(Self {
            location,
            child,
            send,
            healthy: true,
        })
    }

    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn call(&mut self, request: Vec<u8>) -> Result<Vec<u8>> {
        let (reply, receive) = mpsc::channel();
        self.healthy = false;
        self.send
            .send(Work { request, reply })
            .map_err(|_| anyhow::anyhow!("The local worker is unavailable."))?;
        receive.recv_timeout(TIMEOUT).map_err(|error| match error {
            mpsc::RecvTimeoutError::Timeout => anyhow::anyhow!("The local worker timed out."),
            mpsc::RecvTimeoutError::Disconnected => {
                anyhow::anyhow!("The local worker disconnected.")
            }
        })?
    }
}

fn request(question: &str, context: &str, options: &[String], tokens: usize) -> Result<Vec<u8>> {
    ensure!(
        !question.trim().is_empty() && question.chars().count() <= 4000,
        "Enter a question of 1–4000 characters."
    );
    ensure!(
        context.chars().count() <= 8000,
        "Context is limited to 8000 characters."
    );
    ensure!(
        options.is_empty()
            || ((2..=5).contains(&options.len())
                && options
                    .iter()
                    .all(|text| !text.trim().is_empty() && text.chars().count() <= 1000)),
        "Enter two to five nonempty options of at most 1000 characters each."
    );
    ensure!(
        tokens <= 192 && (!options.is_empty() || tokens > 0),
        "Invalid output token limit."
    );
    serde_json::to_vec(
        &json!({"question":question,"context":context,"options":options,
        "compare_static":false,"balance_options":false,"early_exit":false,
        "policy":POLICY,"cycles":CYCLES,"tokens":tokens}),
    )
    .map_err(|_| anyhow::anyhow!("The local worker request could not be encoded."))
}

fn valid_number(value: &Value) -> bool {
    value
        .as_f64()
        .is_some_and(|number| number.is_finite() && number >= 0.0)
}

fn has_keys(value: &Value, keys: &[&str]) -> bool {
    value.as_object().is_some_and(|object| {
        object.len() == keys.len() && keys.iter().all(|key| object.contains_key(*key))
    })
}

fn valid_topology(topology: &Value) -> bool {
    if !has_keys(topology, &["links", "entries", "exits", "signs"]) {
        return false;
    }
    let indices = |key: &str, count: usize, upper: u64| {
        topology[key].as_array().is_some_and(|values| {
            values.len() == count
                && values
                    .iter()
                    .all(|value| value.as_u64().is_some_and(|index| index < upper))
        })
    };
    indices("links", 4, 4)
        && indices("entries", 4, 2)
        && indices("exits", 2, 4)
        && topology["signs"].as_array().is_some_and(|values| {
            values.len() == 4
                && values
                    .iter()
                    .all(|value| matches!(value.as_i64(), Some(-1 | 1)))
        })
}

fn valid_cost(cost: &Value) -> bool {
    let keys = [
        "leaf_calls",
        "edge_changes",
        "entry_changes",
        "exit_changes",
        "sign_changes",
        "closed_paths",
    ];
    has_keys(cost, &keys) && keys.iter().all(|key| cost[*key].is_u64())
}

fn valid_gpu(gpu: &Value, cuda: bool) -> bool {
    if !cuda {
        return gpu.is_null();
    }
    has_keys(
        gpu,
        &[
            "driver_api",
            "cublas",
            "compute",
            "name",
            "total_memory",
            "available_memory",
        ],
    ) && gpu["name"].is_string()
        && gpu["compute"] == json!([6, 1])
        && ["driver_api", "cublas", "total_memory", "available_memory"]
            .iter()
            .all(|key| gpu[*key].is_u64())
        && gpu["available_memory"].as_u64() <= gpu["total_memory"].as_u64()
}

fn valid_answer(answer: &Value, options: &[String]) -> bool {
    if options.is_empty() {
        return answer.is_null();
    }
    if !has_keys(
        answer,
        &[
            "selected",
            "options",
            "probabilities",
            "topologies",
            "cost",
            "cycles",
            "static_baseline",
        ],
    ) {
        return false;
    }
    let Some(selected) = answer["selected"]
        .as_u64()
        .and_then(|n| usize::try_from(n).ok())
    else {
        return false;
    };
    let Some(scores) = answer["probabilities"].as_array() else {
        return false;
    };
    if selected >= options.len()
        || scores.len() != options.len()
        || answer["options"] != json!(options)
        || answer["cycles"].as_u64() != Some(CYCLES as u64)
        || !answer["topologies"].as_array().is_some_and(|topologies| {
            topologies.len() == CYCLES && topologies.iter().all(valid_topology)
        })
        || !valid_cost(&answer["cost"])
        || answer.get("static_baseline") != Some(&Value::Null)
    {
        return false;
    }
    let probabilities: Option<Vec<f64>> = scores.iter().map(Value::as_f64).collect();
    let Some(probabilities) = probabilities else {
        return false;
    };
    probabilities.iter().enumerate().all(|(index, p)| {
        (0.0..=1.000001).contains(p)
            && *p <= probabilities[selected]
            && (index >= selected || *p < probabilities[selected])
    }) && (probabilities.iter().sum::<f64>() - 1.0).abs() <= 1e-4
}

fn response(bytes: &[u8], options: &[String], tokens: usize, cuda: bool) -> Result<Value> {
    let mut envelope: Value = serde_json::from_slice(bytes)
        .map_err(|_| anyhow::anyhow!("The local worker returned invalid JSON."))?;
    ensure!(
        envelope.as_object().is_some_and(|object| object.len() == 1),
        "The local worker returned an invalid response envelope."
    );
    if envelope.get("error").is_some_and(Value::is_string) {
        // Worker diagnostics may contain local paths or details of the model files.
        bail!("The local worker rejected the request. Check the trusted local installation.");
    }
    let result = envelope
        .get_mut("result")
        .map(Value::take)
        .ok_or_else(|| anyhow::anyhow!("The local worker result is missing."))?;
    let expected_backend = if cuda {
        "cuda-sm61-fp32-transformer/cpu-hren"
    } else {
        "cpu-fp32"
    };
    ensure!(
        has_keys(
            &result,
            &[
                "answer",
                "text",
                "backend",
                "gpu",
                "active_models",
                "seconds",
                "first_token_seconds",
                "generated_tokens",
                "tokens_per_second"
            ]
        ) && result["backend"].as_str() == Some(expected_backend)
            && result
                .get("answer")
                .is_some_and(|answer| valid_answer(answer, options))
            && result["text"].is_string()
            && result["active_models"].as_u64() == Some(if options.is_empty() { 1 } else { 6 })
            && valid_number(&result["seconds"]),
        "The local worker returned an incompatible result."
    );
    let generated = result["generated_tokens"]
        .as_u64()
        .filter(|value| *value <= tokens as u64)
        .ok_or_else(|| anyhow::anyhow!("The local worker returned an invalid token count."))?;
    let timings = ["first_token_seconds", "tokens_per_second"];
    ensure!(
        timings
            .iter()
            .all(|key| result.get(*key).is_some_and(|value| {
                if generated == 0 {
                    value.is_null()
                } else {
                    valid_number(value)
                }
            }))
            && valid_gpu(&result["gpu"], cuda),
        "The local worker returned invalid timing or device data."
    );
    Ok(result)
}

impl Runner {
    pub fn status(&self) -> Value {
        let ready = Location::find(false).is_ok();
        let cuda = ready && configured_file("HREN_CUBLAS_DLL", "dll").is_some();
        if let Ok(mut slot) = self.worker.try_lock() {
            self.loaded
                .store(slot.as_mut().is_some_and(Worker::alive), Ordering::Relaxed);
        }
        json!({"ready": ready, "cuda": cuda, "loaded": self.loaded.load(Ordering::Relaxed)})
    }

    fn clear(&self, slot: &mut Option<Worker>) -> Result<()> {
        if let Some(worker) = slot.as_mut() {
            worker.healthy = false;
            terminate(&mut worker.child)?;
        }
        *slot = None;
        self.loaded.store(false, Ordering::Relaxed);
        Ok(())
    }

    pub fn release(&self) -> Result<()> {
        let mut slot = self
            .worker
            .try_lock()
            .map_err(|_| anyhow::anyhow!("The local worker is busy."))?;
        self.clear(&mut slot)
    }

    pub fn run(
        &self,
        question: &str,
        context: &str,
        options: Vec<String>,
        tokens: usize,
        cuda: bool,
    ) -> Result<Value> {
        let request = request(question, context, &options, tokens)?;
        let location = Location::find(cuda)?;
        let mut slot = self
            .worker
            .try_lock()
            .map_err(|_| anyhow::anyhow!("The local worker is busy."))?;
        let reusable = slot
            .as_mut()
            .is_some_and(|worker| worker.healthy && worker.location == location && worker.alive());
        if !reusable {
            self.clear(&mut slot)?;
            *slot = Some(Worker::start(location)?);
            self.loaded.store(true, Ordering::Relaxed);
        }
        let worker = slot
            .as_mut()
            .ok_or_else(|| anyhow::anyhow!("The local worker is unavailable."))?;
        let result = worker
            .call(request)
            .and_then(|bytes| response(&bytes, &options, tokens, cuda));
        if result.is_ok() {
            worker.healthy = true;
        } else {
            self.clear(&mut slot)?;
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    #[test]
    fn request_bounds_and_framing() {
        assert!(request("", "", &[], 1).is_err());
        assert!(request("q", "", &[], 0).is_err());
        assert!(request("q", "", &[], 193).is_err());
        assert!(request("q", "", &["one".into()], 0).is_err());
        assert!(request(&"я".repeat(4001), "", &[], 1).is_err());
        assert!(request("q", &"x".repeat(8001), &[], 1).is_err());
        let encoded = request("я\nq", "context", &["one".into(), "two".into()], 0).unwrap();
        assert!(!encoded.contains(&b'\n'));
        let payload: Value = serde_json::from_slice(&encoded).unwrap();
        assert_eq!(payload["policy"], POLICY);
        assert_eq!(payload["cycles"], CYCLES);
        assert_eq!(payload["question"], "я\nq");
        assert_eq!(payload["balance_options"], false);
    }

    #[test]
    fn exchange_requires_a_complete_bounded_line() {
        let mut input = Vec::new();
        let mut output = Cursor::new(b"{}\n{}\n");
        assert_eq!(exchange(&mut input, &mut output, b"{} ").unwrap(), b"{}\n");
        assert_eq!(input, b"{} \n");
        assert!(exchange(&mut Vec::new(), &mut Cursor::new(b"{}"), b"{}").is_err());
        let long = vec![b'x'; MAX_REPLY + 1];
        assert!(exchange(&mut Vec::new(), &mut Cursor::new(long), b"{}").is_err());
    }

    fn text_result() -> Value {
        json!({"result":{"answer":null,"text":"ok","backend":"cpu-fp32","gpu":null,
            "active_models":1,"seconds":1.0,"first_token_seconds":0.5,
            "generated_tokens":1,"tokens_per_second":1.0}})
    }

    #[test]
    fn response_validates_mode_and_strips_error_details() {
        let example = text_result();
        let bytes = serde_json::to_vec(&example).unwrap();
        assert_eq!(response(&bytes, &[], 1, false).unwrap(), example["result"]);
        assert!(response(&bytes, &[], 1, true).is_err());
        assert!(response(&bytes, &[], 0, false).is_err());
        let err = response(br#"{"error":"private/secret"}"#, &[], 1, false).unwrap_err();
        assert!(!err.to_string().contains("secret"));
        assert!(response(br#"{"result":{},"error":"failure"}"#, &[], 1, false).is_err());
    }

    #[test]
    fn response_checks_choice_and_probability_mass() {
        let options = vec!["one".into(), "two".into()];
        let topology =
            json!({"links":[3,0,1,2],"entries":[0,1,1,0],"exits":[0,2],"signs":[-1,-1,-1,-1]});
        let cost = json!({"leaf_calls":16,"edge_changes":1,"entry_changes":1,"exit_changes":1,"sign_changes":0,"closed_paths":4});
        let mut answer = json!({"selected":1,"options":options,"probabilities":[0.25,0.75],
            "topologies":vec![topology; CYCLES],"cost":cost,"cycles":CYCLES,"static_baseline":null});
        assert!(valid_answer(&answer, &options));
        answer["selected"] = json!(0);
        assert!(!valid_answer(&answer, &options));
        answer["selected"] = json!(1);
        answer["probabilities"] = json!([0.25, 0.80]);
        assert!(!valid_answer(&answer, &options));
    }

    #[test]
    fn runner_is_send_and_sync() {
        fn require<T: Send + Sync>() {}
        require::<Runner>();
        assert!(!local_absolute(Path::new("relative.exe")));
        #[cfg(windows)]
        assert!(!local_absolute(Path::new(r"\\server\share\worker.exe")));
    }
}
