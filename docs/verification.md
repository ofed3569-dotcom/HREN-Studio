# Verification on Windows x64

These observations come from a local release build of 0.1.0 on 31 December 2026, except for the separate worker measurements from 30 December. They are single-machine measurements. They are not minimum specifications or an evaluation of generalization.

## Local classifier

The host ran Windows 11 build 26300, an AMD Ryzen 5 2600, 32 GB of system RAM and a GTX 1050 Ti with 4 GiB of VRAM. Rust 1.100.1 targeted x86_64-pc-windows-gnu. The installed WebView2 runtime version was 159.0.4402.78. The classifier used the CPU.

Run `cargo run --release --locked --example measure`. The timer starts before CSV parsing, deterministic initialization and training for 12 epochs per expert. The three networks use 60 synthetic English and Russian messages. The test times a single parallel graph call per iteration on the English question `Where is my delivery?` after six warm-up examples.

| Observation | Result |
|---|---:|
| Build the demo in memory, including training | 24.814 ms |
| Timed graph calls | 500 |
| Lower median, sorted sample 250 | 0.13670 ms |
| 95th percentile, sorted sample 475 | 0.18310 ms |
| Benchmark process working set after the loop | 9,187,328 bytes |
| Example messages with the expected top class | 6 of 6 |

The six messages are small checks with vocabulary similar to the training set. They do not establish an accuracy rate on real support tickets. The working set is a sample from the benchmark executable. It excludes the desktop renderer and does not measure a peak.

## Separate examples and joint training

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

The joint request took 18.144 ms for eight epochs. The gate has 16,515 parameters, in addition to the 33,161 expert parameters. The optional help desk reply generator has 9,412 parameters. In the same run, a reply to `Please send my invoice` took 14.6458 ms on first use, including generator training, then 0.5614 ms with the cached generator. The two samples illustrate initialization overhead and do not estimate a latency distribution.

## Behavior checks

The local Windows GNU build passed 51 Rust tests in each of the debug and release profiles, including 14 integration tests. The suite includes gradient comparisons against finite differences for a classifier and the joint objective, a scalar Adam update, partial-batch accumulation, recovery of the random sequence, five actual UI template fixtures, class and port incompatibility, cyclic graphs, corrupted project and model files, a restart with saved data, and interrupted training with recovery. The memory checks exercise the admission threshold and file-size limits. They do not force the host to exhaust physical RAM or VRAM.

Sixteen Node tests checked the presentation layer, including cancellation, overlapping commands, edits during saves, late predictions, file selection and stopping a training job while progress updates are in flight. The shared fixtures matched all five graph templates. The distribution check compared the inventory with the lockfile and checked the Windows notice index. The workflow passed `actionlint` locally.

The built-in preview captured 198 frames across nine configurations. It exercised the five screens in English and Russian, both themes, creating a project, training two new experts, Auto Connect, undo and redo, model export and import, saving and reopening a project and comparing a graph with one classifier. It also checked gate weight normalization, variant reload and undo, separate evaluation data, local replies and session checkpoints. The matrix covered 1366×768, 1920×1080 and 2560×1080 at 100%, 125% and 150% WebView zoom. These checks used real rendered content with isolated profiles and fixed test paths. They did not change Windows display settings, drive native file dialogs or test every mouse gesture. The About check verified the contact, the GPL text through its final section and the WebView2 bindings entry in the notices. The standard binary was also launched twice with `--smoke`.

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
