# Verification on Windows x64

## Version 0.5.0

### Visual encoder agreement

A release build ran on a Ryzen 5 2600 with 32 GB RAM under Windows 11. One measured forward pass with resident weights took 126.72 ms on CPU, including preprocessing. A separate double-precision NumPy implementation read the same verified checkpoint, projected independent 16 × 16 RGB blocks and evaluated the full attention stack. It used the error function for GELU. Over 197 × 192 final activations, the mean absolute difference was 0.00000257 and the maximum was 0.00005138. The synthetic 248 × 248 RGB reference uses an identity resize, so it checks the crop, normalization, tensor layout and transformer. It does not measure agreement between different resampling libraries.

### Expert training

The following release-profile timings are individual measurements on the same host and a GTX 1050 Ti. The generated examples are small integration fixtures. The training column includes device setup and validation. Dataset preparation runs on CPU in both cases. Values are rounded to the nearest millisecond.

| Source | Examples before splitting | CPU preparation | CPU training | GPU training |
|---|---:|---:|---:|---:|
| Class folders | 6 | 832 ms | 46 ms | 472 ms |
| Masked images | 8 | 2,354 ms | 163 ms | 602 ms |
| Ordered frame pairs | 4 | 1,169 ms | 59 ms | 570 ms |

The tests use 32 epochs, Adam, learning rate 0.01, batch size 8, seed 42 and a 20% validation request. At these sizes the GPU setup cost dominates. With the bundled demo video, Media Foundation delivered 28 sampled frames and the encoder supplied 14 non-overlapping pairs. A three-epoch signal expert reported training loss 0.00155534 on both devices. These checks cover arithmetic and integration. They do not establish accuracy on real-world photos or performance on other GPUs.

A two-expert graph passed the output of the restoration model to the classifier. Its scores matched direct composition before and after a save and reload. Tests also checked standalone expert import, JSON patch export, an invalid same-length replacement file and the pinned model download. The normal offline test suite uses no downloaded weights.

To repeat the numerical spot checks and the end-to-end Windows tests, point `HREN_DEIT_MODEL` at the [verified checkpoint](vision.md). The tests are opt-in. The second command uses CPU unless `HREN_LEARNING_TEST_DEVICE` is set to `gpu`.

```powershell
cargo test --locked --release --lib real_checkpoint_reference -- --ignored --nocapture
cargo test --locked --release --test learning_modes visual_tokenizer -- --ignored --nocapture --test-threads=1
```

## Version 0.4.0

Release-profile measurements on 2 January 2027 used the Windows 11 workstation with Ryzen 5 2600, 32 GB RAM and a GTX 1050 Ti (4 GiB, driver 572.42). The Rust 1.100.1 Windows GNU checks passed 112 ordinary Rust tests and 33 interface view-model tests. Eight separately enabled hardware tests also passed. The new learning-source integration tests ran on both CPU and the physical GPU, including the video decoder. The original v0.2.0 saved project was reopened with its serialized model weights and predictions preserved. The Windows regression tests include software and remote adapter detection, including the Microsoft Basic Render Driver with a missing software flag.

The [Linux and Windows GNU/MSVC CI run](https://github.com/ofed3569-dotcom/HREN-Studio/actions/runs/53209375914) passed all jobs. The Windows GNU preview completed 35 frames at 1366×768 and 150% scaling with no reported layout issues, trained a corpus expert through the UI, and correctly disabled GPU mode on the software-only runner. The MSI installation, installed application initialization, repair, local identity continuity and uninstall passed. See the [actual application captures](screenshots.md#version-040).

### Learning quality and data sources

| Reproducible test | Observed result |
|---|---|
| Dense ReLU regression, width 4096, one synthetic row, seed 42 | Initial MSE 0.24950153. The legacy Adam step at 0.01 saturates the output and produces MSE 1.44000006 after one update. The stable rate 0.0003125 produces MSE 0.00934730 after 32 updates. |
| Ordered word classifier, six training and two held-out examples, 40 epochs | Fixed-weight held-out cross-entropy 0.71356511 → 0.24350011, accuracy 0/2 → 2/2. |
| Self-supervised numerical sequence, 13 training pairs, one boundary excluded, four trailing validation pairs, 60 epochs | Validation MSE 0.899874 after the first epoch and 0.007705 after the last, on CPU and GPU. |
| Self-supervised synthetic text corpus, 12 disjoint windows, three held out | Next-token validation accuracy 1.0 and loss 0.00367803 after 12 epochs, on CPU and GPU. |
| Shared goal on a numerical graph, 24 trial iterations | CPU objective MSE 0.74261960 → 0.09137636, with 22 accepted improvements. The result after GPU expert training was numerically equivalent. |
| Local silent demonstration video decoded with Media Foundation | 28 sampled frames, 896 patch-training examples, three epochs. Fixed-weight monitored training loss 0.04401670 on CPU and 0.04401671 on GPU. |
| Visual class folders and composed graph | Actual BMP decoding, independent image classification, then transfer of the class probability to a separately trained numerical expert. The graph matches the numeric expert's direct result with the same input. |
| Public HTTPS import | A real request to `https://example.com/` generated a continuation sample from page text. |

These are small, controlled fixtures. The wide-model test isolates a stability defect rather than comparing equal-length training runs. The video objective predicts local RGB values. The corpus test uses repetitive synthetic text and its accuracy describes teacher-forced next-token prediction, not general language understanding.

### Physical training device

The new ordered hybrid classifier and stable numerical Adam updates agreed on CPU and GPU with maximum absolute weight differences of 5.9604645 × 10⁻⁸ and 2.9802322 × 10⁻⁸, respectively. All other image, frame, text, caption and sequence learning service tests were repeated with explicit GPU selection.

The existing 8,404,993-parameter numerical model was retested for one SGD epoch on two rows. CPU took 137.435 ms, GPU took 173.129 ms after 198.175 ms device setup, and the maximum absolute weight difference was 3.7252903 × 10⁻⁹. Actual buffers occupied 100,958,316 bytes. DXGI reported 75,046,912 bytes of current local segment usage. These timings do not establish a speed advantage across larger batches or other adapters.

The four-expert numerical demo achieved MAE 0.02589270 on CPU and 0.02589268 on GPU for 24 root inputs; evaluation identifies one previously observed direct numerical projection. The text-chain demo matched all 9 held-out responses on both devices. The trained classifier mixture retained 22/24 correct, macro F1 0.916503. No additional GPU architecture was physically tested.

To repeat the core and data-source tests:

```powershell
cargo test --locked --release -- --nocapture --test-threads=2
cargo test --locked --release --lib hardware -- --ignored --nocapture --test-threads=1
cargo test --locked --release --test workflow hardware -- --ignored --nocapture --test-threads=1
$env:HREN_LEARNING_TEST_DEVICE='gpu'
cargo test --locked --release --test learning_modes -- --nocapture --test-threads=1
cargo test --locked --release --test learning_modes local_video_decodes_and_trains_actual_temporal_experts -- --ignored --nocapture --test-threads=1
```

The HTTPS fixture is separately ignored in routine CI because it requires authorized network access. The video decode test requires a locally available Media Foundation codec. Legacy-file verification uses a genuine older Studio project specified by `HREN_LEGACY_PROJECT`.

## Version 0.3.0

The release-profile checks on 31 December 2026 used Windows 11 build 26300, an AMD Ryzen 5 2600, 32 GB RAM, and an NVIDIA GTX 1050 Ti with 4 GiB VRAM (driver 572.42). Rust 1.100.1 targets x86_64-pc-windows-gnu. GPU training uses the physical DirectCompute adapter. Inference uses the CPU.

### Reproduce the checks

```powershell
cargo test --locked --release
cargo test --locked --release --lib --test workflow hardware_ -- --ignored --nocapture --test-threads=1
```

The second command requires compatible physical hardware and runs seven additional GPU tests. These cover the legacy classifier kernels and optimizers, numerical and text experts, all three hidden activations, both new MLP families, a large tiled dispatch with a full parameter update, and application-service workflows for heterogeneous experts, graph execution and mixture training. The hardware tests run sequentially.

### CPU and GPU training

One large numerical expert has input size 2, two dense tanh hidden layers of 4,096 and 2,048 units, output size 1 and **8,404,993 trainable parameters**. The test compares CPU and GPU gradients and then trains the same seeded model for one SGD epoch on two synthetic rows in a two-row batch. The CPU and GPU start with identical weights. Both updates change the weights. This is a feasibility and numerical equivalence check, with a tiny dataset and a single epoch.

| Observation | CPU | GTX 1050 Ti |
|---|---:|---:|
| Epoch training time | 153.113 ms | 210.186 ms |
| Separate GPU context and buffer setup | — | 193.373 ms |
| Mean loss | 0.13588838 | 0.13588834 |

The maximum absolute gradient difference in the tiled-dispatch check was 2.2817403 × 10⁻⁸. After the SGD epoch the largest absolute weight difference was 3.7252903 × 10⁻⁹. The adaptive planner allowed up to 63 rows for this model on the tested adapter, while this request used two rows. The actual reusable buffers for the request occupied 100,958,316 bytes including staging and the descriptor. DXGI reported 75,046,912 bytes of current local segment usage for the process after the update. These are sample measurements, not peaks. Buffer allocation and DXGI usage describe different memory scopes.

A separate gradient test exercised dense and residual MLPs with 81,010 and 297,602 parameters, respectively, and each of Tanh, ReLU and Leaky ReLU. The largest observed absolute gradient difference was 4.33065 × 10⁻⁸. The CPU tests also compare multilayer gradients to finite differences and verify cancellation, resource admission and packed-parameter roundtrips.

The Studio service test creates a two-hidden-layer dense model with 512 and 512 units (264,705 parameters), estimates its resources before allocating it, and trains it from a named numerical CSV for three epochs. It then independently trains a residual model with two 384-unit hidden layers and connects the first expert's output to the second expert. It verifies architecture persistence, lossless packed model export, unchanged first-expert weights when adding the second, and identical results on reopening. The times below are individual service requests including device setup.

| Observation | CPU | GTX 1050 Ti |
|---|---:|---:|
| Dense expert training, 8 rows, 3 epochs | 18.97 ms | 209.51 ms |
| Residual expert training, 5 rows, 3 epochs | 9.39 ms | 198.30 ms |
| Sample intermediate signal z | 0.1482189447 | 0.1482189447 |
| Sample final signal risk | -0.4675348103 | -0.4675348103 |

The exact equal sample values verify this composed execution. They do not measure prediction quality. For quality, evaluate an appropriately trained system on independent examples.

Previously released HREN demos were retested on both devices.

| Observation | CPU | GTX 1050 Ti |
|---|---:|---:|
| Train four numeric experts, 192 epochs total | 120.64 ms | 802.59 ms |
| Numerical MAE, 24 examples × 2 fields | 0.02589270 | 0.02589268 |
| Numerical RMSE, same comparisons | 0.03048462 | 0.03048459 |
| Train two text experts, 155 epochs total | 96.78 ms | 737.08 ms |
| Exact text response matches on test set | 9/9 | 9/9 |
| Original jointly trained classifier mixture | 22/24 | 22/24 |

Small jobs are faster on CPU on this host. The hardware tests establish functional agreement with the tested GPU, including a model larger than eight million parameters. They do not establish peak throughput on newer hardware or the maximum model that each adapter can train. The architecture and parameter limits are documented in [training](training.md#limits). Performance depends on actual widths, depth, data, batch, available memory and driver.

### Compatibility and automated checks

The local Windows GNU rustfmt and strict Clippy checks passed. The standard Rust suite passed in debug and release (61 library, one desktop and 19 integration tests). The 30 Node tests cover the interface and architecture/resource estimate workflows. The GPU tests run separately from the standard suite.

The in-process WebView2 preview passed 33 frames at each of nine viewport/zoom combinations (297 frames): 1366×768, 1920×1080 and 2560×1080 at 100%, 125% and 150%. It exercised both languages and themes, actual training and graph evaluation, selection of a 512 → 256 ReLU architecture and its live estimates, and undo/redo of the graph reply-token limit. The earlier overlap between live resource estimates was corrected by serializing requests and rejecting stale responses. The packaged binary is built without the preview feature. The viewport checks do not change native Windows DPI settings or exercise operating-system file dialogs.

An actual project created and saved by Studio 0.2.0 was opened with the new core. The legacy model JSON representation, including weights and optimizer arrays, matched exactly after serialization. Saving and reopening a new copy preserved the graph probabilities. The original project file was not overwritten. The optional ignored test reproduces this check on a saved legacy project by setting `HREN_LEGACY_PROJECT` to the project path and running:

```powershell
cargo test --locked --release --test workflow reopen_legacy_release_project_without_changing_weights -- --ignored
```

Resource tests reject excessive architectures, insufficient available RAM, insufficient GPU budget and over-limit file writes before allocating or replacing a project. No physical exhaustion of system memory was attempted. Cancellation operates within an epoch and leaves the last completed epoch and its optimizer state available for checkpointing.

## Historical checks for 0.2.0

These tests use the release profile on 31 December 2026. The test machine has Windows 11 build 26300, an AMD Ryzen 5 2600, 32 GB RAM and an NVIDIA GTX 1050 Ti with 4 GiB VRAM, driver 572.42. Rust 1.100.1 targets x86_64-pc-windows-gnu. CPU training and inference are local. GPU training uses DirectCompute with the hardware adapter.

### Reproduce the computations

```powershell
cargo test --locked --release --lib --test workflow -- --nocapture
cargo test --locked --release --lib --test workflow hardware_ -- --ignored --nocapture --test-threads=1
```

The second command requires an actual compatible hardware adapter. It runs the four hardware-dependent tests that the standard suite skips. It verifies classifier gradients, sized numeric and reply experts, the original dense mixture, the new recurrent graph, the text chain and continuation on CPU after training on GPU.

### CPU and GPU training (0.2.0)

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
