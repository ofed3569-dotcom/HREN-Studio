# Optional local inference worker

HREN Studio can use a locally installed, trusted HREN Rust executable that implements the `studio-worker` command. The worker is an independent process. The application starts it only for inference and keeps it available for subsequent requests. A standard Studio installation needs no worker or model files.

## Configuration on Windows

Set these environment variables before starting Studio. Use absolute paths on a local disk.

```powershell
$env:HREN_NATIVE_EXE = (Resolve-Path .\HREN\hren.exe).Path
$env:HREN_REFERENCE_DIR = (Resolve-Path .\HREN-4).Path
```

`HREN_REFERENCE_DIR` must point to a compatible, trusted reference tree. The original executable reads the HREN-6 team definition from `studio/assets/team_presets.json`, model references from `studio/models.json`, and adapters from `studio/assets/preset-blocks`. It locates the checkpoints in `HREN-3/models` next to the reference directory. The checkpoint directories must contain the corresponding model configuration, Safetensors weights and local tokenizer files. Obtain the files separately under their applicable terms. Studio does not include them or download them.

The CPU mode needs the two variables above. To enable the CUDA selection, also set an absolute path to the compatible cuBLAS library.

```powershell
$env:HREN_CUBLAS_DLL = (Resolve-Path .\CUDA\cublas64_11.dll).Path
```

The original CUDA backend targets NVIDIA Pascal compute capability 6.1 (`sm_61`). It requires a working NVIDIA driver and compatible cuBLAS, cuBLASLt, NVRTC and NVRTC builtins libraries. The original worker looks for NVRTC alongside cuBLAS. Keep the compatible libraries together. Studio passes the cuBLAS path only for an explicitly selected CUDA request. If CUDA fails, the request reports an error. Users can select CPU for the next request.

Do not point these variables to project content, network drives, untrusted executables, DLLs or model files. The complete reference tree, its model registry and the worker's dependency directory are trusted inputs. The worker runs with the user's permissions. Drive-letter paths are checked, including the resolved paths. Windows can map a remote volume to a local-looking drive letter, so the operator must use an actual local disk. The worker inherits a minimal operating-system environment and starts from its own executable directory. It has no project-controlled launch arguments.

## Request contract

The worker receives one UTF-8 JSON object followed by a newline on stdin. Stdout carries one JSON response line per request. Studio sends a question of 1–4000 characters, an optional context of up to 8000 characters, zero or 2–5 nonempty options of up to 1000 characters each, and a token limit of up to 192. A text request requires a positive token limit. A multiple-choice request can request zero generated tokens for selection alone. Studio uses the Full rewiring policy with four cycles for the multiple-choice graph, without option permutation or early exit.

The following object illustrates the response schema. For timing data from a real run, see [Verification](verification.md).

```json
{
  "answer": null,
  "text": "Example output",
  "backend": "cpu-fp32",
  "gpu": null,
  "active_models": 1,
  "seconds": 2.0,
  "first_token_seconds": 1.5,
  "generated_tokens": 2,
  "tokens_per_second": 1.0
}
```

The actual protocol wraps that object in `{"result": ...}`. Studio validates the wrapper and returns the result object. In a multiple-choice response, `answer` contains `selected` (a zero-based index), `options`, `probabilities`, `topologies`, `cost`, `cycles` and `static_baseline`. The worker reports one active model for plain text and six for the graph. Generated text can be empty, for example when generation reaches a stop token immediately. `first_token_seconds` and `tokens_per_second` are null when no tokens have been generated. CUDA replies use the backend identifier `cuda-sm61-fp32-transformer/cpu-hren` and include GPU information.

Studio limits a response line to 1 MiB and a request, including worker initialization and pipe I/O, to 15 minutes after the worker process starts. A worker rejection, invalid response, premature exit or timeout causes the cached process to be released. Absolute paths and diagnostic text from worker failures are omitted from API errors. Concurrent calls return a busy error. A new request restarts the worker when the executable, reference location or selected device changes. Releasing the worker frees its model cache and CUDA context by ending the process.

The status values `ready` and `cuda` describe available configuration files and directories. They do not prove that the weights, executable protocol, driver or hardware are compatible. `loaded` reports the presence of the worker process and does not guarantee that each model has finished loading. The original runtime can retain six FP32 checkpoints in host memory when working with options. Its CPU and CUDA paths can require substantial RAM, even when only one checkpoint is resident on the GPU at a time.
