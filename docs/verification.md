# Verification on Windows x64

These observations come from a local release build of 0.1.0 on 30 December 2026. They are single-machine measurements. They are not minimum specifications or an evaluation of generalization.

## Local classifier

The host ran Windows 11 build 26300, an AMD Ryzen 5 2600, 32 GB of system RAM and a GTX 1050 Ti with 4 GiB of VRAM. Rust 1.100.1 targeted x86_64-pc-windows-gnu. The installed WebView2 runtime version was 159.0.4402.78. The classifier used the CPU.

Run `cargo run --release --locked --example measure`. The timer starts before CSV parsing, deterministic initialization and training for 12 epochs per expert. The three networks use 60 synthetic English and Russian messages. The test times a single parallel graph call per iteration on the English question `Where is my delivery?` after six warm-up examples.

| Observation | Result |
|---|---:|
| Build the demo in memory, including training | 23.958 ms |
| Timed graph calls | 500 |
| Lower median, sorted sample 250 | 0.11790 ms |
| 95th percentile, sorted sample 475 | 0.12630 ms |
| Benchmark process working set after the loop | 9,170,944 bytes |
| Example messages with the expected top class | 6 of 6 |

The six messages are small checks with vocabulary similar to the training set. They do not establish an accuracy rate on real support tickets. The working set is a sample from the benchmark executable. It excludes the desktop renderer and does not measure a peak.

## Behavior checks

The local Windows GNU build passed 36 Rust tests in both debug and release profiles, including nine integration tests. The suite includes a finite-difference gradient comparison, a scalar Adam update, partial-batch accumulation, recovery of the random sequence, five actual UI template fixtures, class and port incompatibility, cyclic graphs, corrupted project and model files, a restart with saved data, and interrupted training with recovery. The memory checks exercise the admission threshold and file-size limits. They do not force the host to exhaust physical RAM or VRAM.

Twelve Node tests checked the presentation layer, including cancellation, overlapping commands, edits during saves, late predictions, file selection and stopping a training job while progress updates are in flight. The shared fixtures matched all five graph templates. The distribution check compared the inventory with the lockfile and checked the Windows notice index. The workflow passed `actionlint` locally.

The built-in preview captured 144 frames across nine configurations. It exercised the five screens in English and Russian, both themes, creating a project, training two new experts, Auto Connect, undo and redo, model export and import, saving and reopening a project and comparing a graph with one classifier. The matrix covered 1366×768, 1920×1080 and 2560×1080 at 100%, 125% and 150% WebView zoom. These checks used real rendered content with isolated profiles and fixed test paths. They did not change Windows display settings, drive native file dialogs or test every mouse gesture. The About check verified the contact, the GPL text through its final section and the WebView2 bindings entry in the notices. The standard binary was also launched twice with `--smoke`.

## Separately installed local worker

The optional worker was exercised with local checkpoints outside this repository. Reproduction requires the same worker, model registry, weights and compatible libraries. Use the [configuration instructions](local-worker.md), then run the measurement example with `-- cpu` or `-- cuda`. The following times come from the worker's own request timer, which excludes process and device initialization.

| Request | CPU | CUDA |
|---|---:|---:|
| First generation, 8 tokens | 6.784 s | 25.905 s |
| Repeated generation, 8 tokens | 2.244 s | 0.238 s |
| Three choices, six models | 35.145 s | 27.123 s |

Both devices selected the answer 4 to the arithmetic check. The largest absolute difference between the three output scores was below 0.00000032 in this case. This is a single comparison. It cannot establish equivalence for all prompts or models.

The NVIDIA device reported compute capability 6.1. The optional runtime used CUDA 11.8 libraries. Device-wide memory samples from the NVIDIA utility ranged from a pre-run 783 MiB to an observed maximum of 3,133 MiB and returned to 783 MiB after worker release. Samples include the display and other processes and can miss shorter peaks. GPU training, other GPU generations and memory exhaustion on the device were not tested.

The hosted workflow, MSVC build and installation on a second PC remain unverified.
