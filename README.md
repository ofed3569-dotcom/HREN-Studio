# HREN Studio

**Build, train and connect AI experts on your own hardware.** A visual AI experimentation platform written in Rust.

[Русский](README.ru.md) · [29-second demo](docs/media/demo.mp4) · [Build for Windows](docs/build.md) · [Test results](docs/verification.md)

![A real run of the help desk graph, with the three active classifiers and their connections highlighted](docs/media/builder.png)

Start with one question. Does a classifier that looks at spelling agree with one that looks at whole words? Train both, connect them, then compare their predictions on the same message. The included project runs offline on the CPU.

**v0.1.0 · Public Alpha** · **[GPLv3](LICENSE) + [Commercial License](COMMERCIAL.md)**

## Try it

1. Open HREN Studio and choose **Try Demo**. Three small networks train on [60 synthetic messages](assets/helpdesk.csv). Builder opens with their connections in place.
2. Select **Test graph**. In Playground, choose **Keywords** under **Compare with** and click **Run test**.
3. Try `Please send my invoice`. Compare the Billing scores and return to Builder to see which experts ran.
4. Switch to **Templates → Routed**. Set the router keyword to `invoice`. Run the same message and then remove that word. Watch which expert becomes active.

[See the result screen](docs/media/playground.png) · [Follow the walkthrough](docs/demo.md)

## What you can build

- **Independent classifiers.** Train on UTF-8 CSV using words, character sequences or both. Add, duplicate and retrain experts individually.
- **Executable graphs.** Drag nodes, connect typed ports, undo edits, arrange a graph automatically or start with a template.
- **Repeatable experiments.** Compare one model with a graph or the preceding run. Inspect scores, timings, working memory and the number of active parameters.
- **Portable projects.** Save the graph, examples and training state. Resume from a checkpoint or export one classifier without the training texts.
- **A local desktop workspace.** English and Russian, dark and light themes, no required account or model download.

## Quick start

Extract `HREN-Studio-0.1.0-win64.zip` and run `HREN-Studio.exe` next to `WebView2Loader.dll`. The matching source archive is `hren-studio-0.1.0-source.zip`. To build from source, install stable Rust with Clippy and rustfmt and the tools for your Windows target. In PowerShell 7 run the following from the repository root.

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
| Parallel ensemble | An aggregator averages probabilities or counts votes. |
| Routed | A keyword selects one of two branches. |
| Hierarchical | A group of predictions feeds a second aggregator. |

## Measured locally

On one Ryzen 5 2600 desktop, the release benchmark created and trained all three demo networks in **23.96 ms**. For 500 warm graph calls, the median was **0.118 ms** and the 95th percentile **0.126 ms**. All six illustrative prompts produced the expected top class. These checks cover a small synthetic example. They do not predict performance on your dataset. [Reproduce the measurements](docs/verification.md).

## Architecture and limits

HREN stands for *Hierarchical Recurrent Expert Network*. The editable graph in this release is acyclic. Its built-in models are two-layer text classifiers with a 32-unit hidden layer. They run independently and exchange predictions. A keyword router selects a branch without a learned gate. There is no weight merging, shared hidden state or joint training in this graph. Adding parameter counts does not establish model quality.

The desktop uses MVVM. The Rust service owns the networks and project files. A separate view model handles commands, edits and results. The [CI workflow](.github/workflows/ci.yml) tests the engine on Linux and checks Windows GNU and MSVC builds.

A project holds up to 24 experts. Graph experts must use matching class labels. Import accepts the Studio classifier format. The included networks do not generate text. Local chat and multiple-choice inference appear only when a separate compatible Rust worker and licensed model files are configured.

[Architecture](docs/architecture.md) · [Training and limits](docs/training.md) · [Adding a module](docs/modules.md) · [Licenses](docs/licenses.md)

## Next steps

The [roadmap](ROADMAP.md) covers held-out evaluation, named variants, checkpoint management and device testing. To report a problem, start with the bundled data and include the steps to reproduce it. Please read [Contributing](CONTRIBUTING.md) and [Security](SECURITY.md) before sharing files.

## License and contact

Choose [GNU GPL version 3](LICENSE) for royalty-free use, including commercial use, under the GPL. For other distribution terms, such as shipping a closed-source modification, contact the copyright holder for a separate [commercial license](COMMERCIAL.md). The optional worker and external models are separate products. See [third-party notices](THIRD-PARTY-NOTICES.txt).

[Copyright and contact](AUTHORS.md) · [me@olegfed.ru](mailto:me@olegfed.ru)

Copyright (c) 2026 me@olegfed.ru
