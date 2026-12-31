# Verification on Windows x64

## Version 0.2.0

These tests use the release profile on 31 December 2026. The test machine has Windows 11 build 26300, an AMD Ryzen 5 2600, 32 GB RAM and an NVIDIA GTX 1050 Ti with 4 GiB VRAM, driver 572.42. Rust 1.100.1 targets x86_64-pc-windows-gnu. CPU training and inference are local. GPU training uses DirectCompute with the hardware adapter.

### Reproduce the computations

```powershell
cargo test --locked --release --lib --test workflow -- --nocapture
cargo test --locked --release --lib --test workflow hardware_ -- --ignored --nocapture --test-threads=1
```

The second command requires an actual compatible hardware adapter. It runs the four hardware-dependent tests that the standard suite skips. It verifies classifier gradients, sized numeric and reply experts, the original dense mixture, the new recurrent graph, the text chain and continuation on CPU after training on GPU.

## CPU and GPU training

Each elapsed training value below is from a single application-service request, including initialization and device setup. The numeric experts each have independent training tables. The six-round graph is evaluated by CPU inference on 24 separate inputs, with risk and margin normalized into [-1,1]. The text evaluation uses nine distinct test messages. See [how the examples were made](hren-flow.md).

| Observation | CPU | GTX 1050 Ti |
|---|---:|---:|
| Train four numeric experts, 192 epochs total | 117.18 ms | 877.89 ms |
| Numerical MAE, 24 examples × 2 fields | 0.02589270 | 0.02589268 |
| Numerical RMSE, same comparisons | 0.03048462 | 0.03048459 |
| Train two text experts, 155 epochs total | 115.49 ms | 548.69 ms |
| Exact text response matches on test set | 9/9 | 9/9 |
| Original jointly trained classifier mixture | 22/24 | 22/24 |

The numeric CPU graph's sample output was margin 0.27860555 and risk 0.01788614. The corresponding GPU-trained graph returned margin 0.27860549 and risk 0.01788620. The GPU and CPU versions used identical input data and model seeds. The test checked memory transmission at all six rounds, changed the iteration count, added another model while comparing the first exported model's bytes, saved and restored the graph. The text-chain test compared the second expert alone on the first expert's actual generated text and confirmed the chain's result.

In a separate renderer run, four rounds gave MAE 0.02558 and RMSE 0.03007 compared with six rounds at MAE 0.02589 and RMSE 0.03048. More rounds do not guarantee lower error. These small fixtures demonstrate reproducible execution, not generalization to real physical or language problems.

### Numerical equivalence and resources

| Hardware unit test, one SGD epoch | Width | Maximum absolute loss difference | Maximum absolute weight difference |
|---|---:|---:|---:|
| Signal regression | 256 | 1.49 × 10⁻⁸ | 7.45 × 10⁻⁹ |
| Signal classifier | 64 | 0 | 3.73 × 10⁻⁹ |
| Text generator | 128 | 0 | 7.45 × 10⁻⁹ |

The regression test uses 259 rows, with a 257-row batch that crosses the shader chunk bound of 256. The text generator uses 80 response tokens plus EOS across the vocabulary, exceeding the earlier 64-output dimension. The CPU gradient test also compares the numerical regression gradient against finite differences. Existing text classifier Adam and SGD gradient tests passed.

The allocated reusable GPU work buffer is 2,887,700 bytes, plus a staging buffer of the same size. DXGI reported 10,465,280 bytes of local segment usage for the process after the measured application jobs. The NVIDIA utility reported 1,308 MiB device-wide usage before the series and 1,299 MiB afterwards, including other processes and the display. They are samples, not peaks. The admission tests exercise insufficient available RAM, insufficient GPU budget and bounded datasets. Physical memory is not exhausted during testing.

The adapter probe handles hardware Direct3D 11 devices across vendors. The measurements verify the GTX 1050 Ti only. Modern NVIDIA, AMD, Intel and integrated graphics use the same supported API when their drivers provide it. Benchmark additional adapters before making device-specific performance claims.

### Application checks

Local Windows GNU checks passed rustfmt, Clippy with warnings denied, debug and release builds and 72 standard Rust tests in each profile (53 library, one desktop and 18 integration tests). Four additional hardware tests passed on the physical GTX 1050 Ti. The 24 Node tests and shared graph fixtures passed. The standard Rust suite exercises the legacy format, independent training and checkpointing, categorical and regression gradients, learned response decoding, sized models, incompatible and corrupt input, typed graph fan-in, signal passing, task-specific evaluation, delayed state, work limits, variants and export/import. Hardware-dependent tests execute separately.

The in-process WebView2 preview checked 33 frames at each of nine viewport/zoom combinations (297 frames): 1366×768, 1920×1080 and 2560×1080 at 100%, 125% and 150%. It covers English and Russian, both themes, the original graph workflow, both new composable demos, changing a numeric input and restoring the example, and choosing a model width. Native Windows display settings, OS file dialogs and user interviews require separate checks.

The per-user installer test also exercised an installation of 0.1.0, major upgrade to 0.2.0, preservation of a valid installation key and certificate, the installed application's startup, repair and removal. Windows Installer product registration was checked using both exact product codes. No trusted root or publisher entry was added. This was an isolated silent installation cycle.

## Historical checks for 0.1.0

These observations come from a local release build of 0.1.0 on 31 December 2026, except for the separate worker measurements from 30 December. They are single-machine measurements. They are not minimum specifications or an evaluation of generalization.

### Local classifier

The host ran Windows 11 build 26300, an AMD Ryzen 5 2600, 32 GB of system RAM and a GTX 1050 Ti with 4 GiB of VRAM. Rust 1.100.1 targeted x86_64-pc-windows-gnu. The installed WebView2 runtime version was 159.0.4402.78. The first benchmark used the CPU.

Run `cargo run --release --locked --example measure`. The timer starts before CSV parsing, deterministic initialization and training for 12 epochs per expert. The three networks use 60 synthetic English and Russian messages. The test times a single parallel graph call per iteration on the English question `Where is my delivery?` after six warm-up examples.

| Observation | Result |
|---|---:|
| Build the demo in memory, including training | 28.405 ms |
| Timed graph calls | 500 |
| Lower median, sorted sample 250 | 0.11800 ms |
| 95th percentile, sorted sample 475 | 0.19180 ms |
| Benchmark process working set after the loop | 10,227,712 bytes |
| Example messages with the expected top class | 6 of 6 |

The six messages are small checks with vocabulary similar to the training set. They do not establish an accuracy rate on real support tickets. The working set is a sample from the benchmark executable. It excludes the desktop renderer and does not measure a peak.

### Separate examples and joint training

The [test CSV](../assets/helpdesk-test.csv) contains 24 synthetic messages, eight per class. These rows were separate from training. The benchmark started a fresh demo, saved a mean graph variant, trained the gate and experts together, and evaluated both topologies with the updated expert weights.

| Graph and expert weights | Correct | Macro F1 | Tied outputs |
|---|---:|---:|---:|
| Mean, initial independent weights | 22/24 | 0.91650 | 0 |
| Neural gate, jointly trained experts | 22/24 | 0.91650 | 0 |
| Mean, same jointly trained experts | 22/24 | 0.91650 | 0 |

All three runs produced the same confusion matrix. One billing message was classified as a return and one delivery message as billing. No improvement in classification accuracy was observed. This is a small, single-seed fixture.

| True label | Predicted Billing | Delivery | Returns |
|---|---:|---:|---:|
| Billing | 7 | 0 | 1 |
| Delivery | 1 | 7 | 0 |
| Returns | 0 | 0 | 8 |

The joint request took 15.759 ms for eight epochs. The gate has 16,515 parameters, in addition to the 33,161 expert parameters. The optional help desk reply generator has 9,412 parameters. In the same run, a reply to `Please send my invoice` took 14.8794 ms on first use, including generator training, then 0.5455 ms with the cached generator. The two samples illustrate initialization overhead and do not estimate a latency distribution.

### Previous classifier CPU/GPU comparison

Run this on a Windows machine with a physical Direct3D 11 adapter. The tests require hardware and fail on an unavailable GPU. They run separately from the standard CI suite.

```powershell
cargo test --locked --release --lib --test workflow hardware_ -- --ignored --nocapture --test-threads=1
```

A second run compared the same data and seeds through the application service. The GPU was a GTX 1050 Ti, driver 572.42. These are elapsed times for individual service requests including device setup. They differ from the in-memory benchmark above.

| Request | Ryzen 5 2600 | GTX 1050 Ti via DirectCompute |
|---|---:|---:|
| Train three experts, 12 epochs each | 23.75 ms | 430.18 ms |
| Joint training, 8 epochs | 12.72 ms | 251.57 ms |
| Correct after joint training | 22/24 | 22/24 |
| Macro F1 | 0.91650 | 0.91650 |

On this tiny dataset the CPU was faster. The largest absolute difference across the tested word, character and hybrid gradients was 0.00000191. The largest observed parameter difference after three epochs with Adam or SGD was 0.00000307 or less. A 64-class case exercised partial batches and the 256-row GPU chunk boundary. The tests also reopened a jointly trained project and continued training on CPU. These checks cover one adapter and finite examples.

The GPU work buffer was 803,600 bytes. The local process usage reported by DXGI was 8,368,128 bytes at completion. The overall GPU usage reported by the NVIDIA utility was 1,109 MiB before and after the test series. None of these samples measures peak usage. An artificial budget test rejected an allocation with insufficient headroom. The machine was not forced to exhaust VRAM.

### Behavior checks

The local Windows GNU build passed 54 standard Rust tests in each of the debug and release profiles, including 15 integration tests. Both hardware tests above passed separately in both profiles. The suite includes gradient comparisons against finite differences for a classifier and the joint objective, a scalar Adam update, partial-batch accumulation, recovery of the random sequence, five actual UI template fixtures, class and port incompatibility, cyclic graphs, corrupted project and model files, a restart with saved data, and interrupted training with recovery. The memory checks exercise the admission threshold and file-size limits. They do not force the host to exhaust physical RAM or VRAM.

Twenty Node tests checked the presentation layer, including cancellation, overlapping commands, edits during saves, late predictions, file selection and stopping a training job while progress updates are in flight. The shared fixtures matched all five graph templates. The distribution check compared the inventory with the lockfile and checked the Windows notice index. The workflow passed `actionlint` locally.

The built-in preview captured 198 frames across nine configurations. It exercised the five screens in English and Russian, both themes, creating a project, training two new experts, Auto Connect, undo and redo, model export and import, saving and reopening a project and comparing a graph with one classifier. It also checked gate weight normalization, variant reload and undo, separate evaluation data, local replies, session checkpoints and explicit GPU training through the wizard on compatible hardware. The matrix covered 1366×768, 1920×1080 and 2560×1080 at 100%, 125% and 150% WebView zoom. These checks used real rendered content with isolated profiles and fixed test paths. They did not change Windows display settings, drive native file dialogs or test every mouse gesture. The About check verified the contact, the GPL text through its final section and the WebView2 bindings entry in the notices. The standard binary was also launched twice with `--smoke`.

### Installation checks

On the same Windows PC, the per-user MSI installed ten files and a Start menu shortcut. The installed renderer started with a temporary profile. The identity helper signed and verified a fresh challenge. Checks confirmed a non-exportable user key and no matching certificate in the root, trusted publisher or personal stores. A full repair preserved the certificate thumbprint. Uninstall removed the program folder, shortcut, component registration, certificate and key. A failed earlier test build also rolled back without leaving an installation or key.

The test used Windows Installer in silent mode. It did not exercise the native setup dialog, a different Windows account, an upgrade from a previous release or publisher signing. See [the test command](build.md#test-the-installation).

### Separately installed local worker

The optional worker was exercised with local checkpoints outside this repository. Reproduction requires the same worker, model registry, weights and compatible libraries. Use the [configuration instructions](local-worker.md), then run the measurement example with `-- cpu` or `-- cuda`. The following times come from the worker's own request timer, which excludes process and device initialization.

| Request | CPU | CUDA |
|---|---:|---:|
| First generation, 8 tokens | 6.784 s | 25.905 s |
| Repeated generation, 8 tokens | 2.244 s | 0.238 s |
| Three choices, six models | 35.145 s | 27.123 s |

Both devices selected the answer 4 to the arithmetic check. The largest absolute difference between the three output scores was below 0.00000032 in this case. This is a single comparison. It cannot establish equivalence for all prompts or models.

The NVIDIA device reported compute capability 6.1. The optional runtime used CUDA 11.8 libraries. Device-wide memory samples from the NVIDIA utility ranged from a pre-run 783 MiB to an observed maximum of 3,133 MiB and returned to 783 MiB after worker release. Samples include the display and other processes and can miss shorter peaks. This external worker was tested for inference only. Other GPU generations and physical device memory exhaustion were not tested.

The version 0.1.0 hosted workflow subsequently passed Linux, Windows GNU and Windows MSVC jobs, including the per-user MSI integration test. A manual test on a second physical PC is still needed.
