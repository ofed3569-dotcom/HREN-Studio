# HREN Studio

**Build, train and connect AI experts on your own hardware.** A visual AI experimentation platform written in Rust.

[Русский](README.ru.md) · [29-second demo](docs/media/demo.mp4) · [Build for Windows](docs/build.md) · [Test results](docs/verification.md)

![A real run of the help desk graph, with the three active classifiers and their connections highlighted](docs/media/builder.png)

Start with one question. Does a classifier that looks at spelling agree with one that looks at whole words? Train both, connect them, then compare their predictions on the same message. The included project works offline. A CPU is enough.

**v0.1.0 · Public Alpha** · **[GPLv3](LICENSE) + [Commercial License](COMMERCIAL.md)**

## Try it

1. Open HREN Studio and choose **Try Demo**. Three small networks train on [60 synthetic messages](assets/helpdesk.csv). Builder opens with their connections in place.
2. Select **Test graph**. In Playground, choose **Keywords** under **Compare with** and click **Run test**.
3. Try `Please send my invoice`. Compare the Billing scores and return to Builder to see which experts ran.
4. Switch to **Templates → Routed**. Set the router keyword to `invoice`. Run the same message and then remove that word. Watch which expert becomes active.

[See the result screen](docs/media/playground.png) · [Compare configurations](docs/media/comparison.png) · [Follow the walkthrough](docs/demo.md)

## What you can build

- **Choose a device.** Train on the CPU or a Direct3D 11 GPU. Auto keeps small jobs on the CPU. [See how the modes work](docs/training.md#training-device).
- **Independent classifiers.** Train on UTF-8 CSV using words, character sequences or both. Add, duplicate and retrain experts individually.
- **Executable graphs.** Drag nodes, connect typed ports, undo edits, arrange a graph automatically or start with a template.
- **Learned combinations.** Select the aggregator in a parallel graph and choose **Train mixture**. A small network learns how much weight to give each expert on each message.
- **Repeatable experiments.** Save up to six graphs in **Variants**. Compare them on the [24 test messages](assets/helpdesk-test.csv) or your own CSV. Inspect accuracy, macro F1, per-class scores, timings and active parameters.
- **Portable projects.** Save the graph, examples and training state. Choose a session checkpoint on Home to resume training or export one classifier without the training texts.
- **A local desktop workspace.** English and Russian, dark and light themes, no required account or model download.

## Quick start

On Windows 11 x64, choose one distribution and check its SHA-256 digest in `SHA256SUMS.txt`.

- **Installer** — run `HREN-Studio-0.1.0-win64.msi` and open HREN Studio from Start. Setup creates a local certificate for your Windows profile. [How the installation identity works](docs/installation.md).
- **Portable** — extract `HREN-Studio-0.1.0-win64.zip`. Run `HREN-Studio.exe` next to `WebView2Loader.dll`. This option creates no certificate.

The installer and application are unsigned. The matching source archive is `hren-studio-0.1.0-source.zip`.

To build from source, install stable Rust with Clippy and rustfmt and the tools for your Windows target. In PowerShell 7 run the following from the repository root.

```powershell
./scripts/check-windows.ps1 -Smoke
```

The script stages the GNU loader and tests startup. See the [build guide](docs/build.md) for manual steps. To train on your own data, follow [Create an expert](docs/experts.md).

### Requirements

The desktop target is Windows 11 x64 with the Microsoft Edge WebView2 Runtime. A CPU is sufficient for all bundled graphs. No GPU, CUDA toolkit, Python interpreter or PyTorch installation is required. The smallest supported display tested was 1366×768. A minimum RAM figure has not been established. The optional [language-model worker](docs/local-worker.md) has separate hardware and model requirements.

## Choose a configuration

| Template | How the prediction is made |
|---|---|
| Single expert | One classifier reads the text. |
| Sequential | Each subsequent expert averages its own prediction with the previous one. |
| Parallel ensemble | Average probabilities, count votes or train a neural gate. |
| Routed | A keyword selects one of two branches. |
| Hierarchical | A group of predictions feeds a second aggregator. |

## Measured locally

On a Ryzen 5 2600, creating and training all three demo networks took **28.41 ms**. Across 500 warm CPU calls, the median for the parallel graph was **0.118 ms** and the 95th percentile **0.192 ms**. With the same 60 messages the CPU trained faster than a GTX 1050 Ti. See the [direct comparison](docs/verification.md#cpu-and-gpu-training).

The original mean ensemble and the jointly trained mixture both got **22 of 24** separate synthetic examples right (macro F1 **0.9165**). Joint training did not improve the score on this set. These measurements do not predict performance on real support tickets. [Reproduce the measurements](docs/verification.md).

## Architecture and limits

HREN stands for *Hierarchical Recurrent Expert Network*. The editable graph in this release is acyclic. Its built-in models are two-layer text classifiers with a 32-unit hidden layer. The default graph combines independent predictions. A keyword router runs one branch. The optional dense mixture trains 2–8 parallel experts and a gate together, then runs every participating expert on each request. Graph variants share the latest weights. Save a separate project to keep a baseline. No operator merges weights or passes hidden states. Adding parameter counts does not establish model quality.

The desktop uses MVVM. The Rust service owns the networks and project files. A separate view model handles commands, edits and results. The [CI workflow](.github/workflows/ci.yml) tests the engine on Linux and checks Windows GNU and MSVC builds.

A project holds up to 24 experts. Graph experts must use matching class labels. Import accepts the Studio classifier format. Choose **Help desk chat · demo** in Playground for brief replies about billing, delivery and returns. An offline next-word model uses the graph’s classification. It cannot access orders or remember earlier messages. Larger language models and multiple-choice inference require a separate compatible Rust worker and licensed model files.

[Architecture](docs/architecture.md) · [Training and limits](docs/training.md) · [Adding a module](docs/modules.md) · [Licenses](docs/licenses.md)

## Next steps

The [roadmap](ROADMAP.md) covers independent weight snapshots, evaluation exports and device testing. To report a problem, start with the bundled data and include the steps to reproduce it. Please read [Contributing](CONTRIBUTING.md) and [Security](SECURITY.md) before sharing files.

## License and contact

Choose [GNU GPL version 3](LICENSE) for royalty-free use, including commercial use, under the GPL. For other distribution terms, such as shipping a closed-source modification, contact the copyright holder for a separate [commercial license](COMMERCIAL.md). The optional worker and external models are separate products. See [third-party notices](THIRD-PARTY-NOTICES.txt).

[Copyright and contact](AUTHORS.md) · [me@olegfed.ru](mailto:me@olegfed.ru)

Copyright (c) 2026 me@olegfed.ru
