
# HREN Studio

**Build, train and connect AI experts on your own hardware.** An open visual AI experimentation platform written in Rust.

[Русский](README.ru.md) · [32-second HREN demo](docs/media/hren-demo.mp4) · [Website](https://ofed3569-dotcom.github.io/HREN-Studio/) · [Windows installation](docs/installation.md) · [Training guide](docs/training.md) · [Test results](docs/verification.md)

![An executed recurrent network with independently trained specialists and a memory node](docs/media/network-active.png)

Train several small neural networks on separate datasets. Connect their text or named numerical outputs to other experts. Add a memory node to let the network refine a result over several rounds. The included demos run offline on a CPU or a compatible GPU.

**v0.2.0 · Public Alpha** · **[GPLv3](LICENSE) + [Commercial License](COMMERCIAL.md)**

## First experiment

1. On Home choose **HREN network demo**. Four networks learn heat, energy budget, cooling and assessment from separate synthetic datasets.
2. Select **Test graph**, then **Run test**. Inspect the final risk and margin values, and the signals passed between experts during six rounds.
3. Open Builder and save a variant with fewer rounds. Evaluate both graphs on the separate test set in Playground.
4. Try **Text flow demo** from Home. One independently trained text expert identifies the intent, and another generates an action from that text.

[Full walkthrough and datasets](docs/hren-flow.md) · [Numerical result](docs/media/network-result.png) · [Text result](docs/media/text-flow-result.png)

## Train your own experts

| Expert | Receives | Produces |
|---|---|---|
| Text classifier | Text | Class probabilities |
| Signal classifier | Named numbers | Class probabilities |
| Signal regression | Named numbers | Named numbers |
| Text generator | Text | Learned short response |

Create a project, choose **Add Expert**, select the type, import a UTF-8 CSV and train. Choose a hidden width of 32, 64, 128 or 256 units, a training profile and a CPU/GPU mode. Attach experts to the graph and connect output field names to matching input fields. An expert can keep learning independently when other experts are already trained.

- **Interacting networks.** Fan-in, hierarchical composition, named signal merging, text chains and recurrent feedback through explicit memory. Each request starts with zero memory and executes a bounded number of rounds.
- **Ensembles and mixtures.** The original classifier templates remain available. Compare mean, voting, a keyword route and an optional jointly trained dense neural gate.
- **Reproducible experiments.** Compare up to six graph variants on an independent test set. See accuracy and F1, numerical MAE/RMSE, or exact text matches for the selected task.
- **Local workflow.** Export one expert or save a project with its model weights, optimizer state, graph and datasets. Recover a training checkpoint and continue on another supported device.
- **Training devices.** CPU reference implementation and a hardware-only Direct3D 11 compute path. Auto considers dataset and model size and the GPU's memory budget. [Requirements and device selection](docs/training.md#training-device).

## Quick start

On Windows 11 x64, choose one distribution and check its SHA-256 digest in the release's `SHA256SUMS.txt`.

- **Installer** — run `HREN-Studio-0.2.0-win64.msi` and open HREN Studio from Start. Setup creates a local certificate for your Windows profile. [How the installation identity works](docs/installation.md).
- **Portable** — extract `HREN-Studio-0.2.0-win64.zip`. Run `HREN-Studio.exe` alongside `WebView2Loader.dll`.

The installer and application are unsigned. The matching source archive is `hren-studio-0.2.0-source.zip`.

To build from source, install stable Rust, Clippy, rustfmt and the tools for your Windows target. In PowerShell 7 run the following command at the repository root.

```powershell
./scripts/check-windows.ps1 -Smoke
```

[Build guide](docs/build.md) · [Create an expert](docs/experts.md) · [Bilingual interface screenshots](docs/screenshots.md)

### Hardware

Windows 11 x64 and Microsoft Edge WebView2 Runtime. GPU training uses DirectCompute Shader Model 5.0 on a hardware adapter with Direct3D feature level 11.0 or above. NVIDIA, AMD and Intel adapters can be selected by the same hardware path when their drivers support these capabilities. The CPU path works without a dedicated GPU. Python, PyTorch, CUDA and model downloads are unnecessary for the included trainable experts. Hardware execution has been verified on one GTX 1050 Ti. See [measurements and remaining checks](docs/verification.md).

## Measured locally

Four independently trained numerical experts composed into a six-round graph achieved MAE **0.02589** and RMSE **0.03048** across two normalized output fields on 24 separately generated inputs. Both CPU and GPU training yielded nearly the same results. Two learned text experts chained together returned the expected action on all nine held-out sample messages. The original classification demo remains available, along with its recorded baseline and mixture results.

These are small, deterministic synthetic experiments. They demonstrate composition and execution. Quality on a new problem must be evaluated using suitable data.

## Architecture and limits

HREN stands for *Hierarchical Recurrent Expert Network*. An expert is a small separately trainable neural network with a defined input and output contract. The flow executor moves actual values and text between experts, updates memory simultaneously between rounds and records a trace. The legacy ensemble executor retains its original probability semantics.

The core uses a configurable single hidden layer and FP32. Numerical inputs and outputs use the range [-1, 1]. Text generation is greedy next-word prediction with a vocabulary of up to 256 tokens and at most 64 generated tokens. These compact experts support controlled, supervised tasks. General-purpose language modeling, arbitrary external model training and hidden-state weight merging remain outside the built-in model family.

The app uses MVVM, has English and Russian interfaces and light and dark themes. Rust owns project state, training and graph evaluation. The view model owns desktop commands and rendering state. [Architecture](docs/architecture.md) · [Resource limits](docs/training.md#limits) · [Adding a module](docs/modules.md) · [CI](.github/workflows/ci.yml)

## Participate

Read the [roadmap](ROADMAP.md), [contribution guidance](CONTRIBUTING.md) and [security notes](SECURITY.md). Use synthetic or public data in issues. Report the task, selected device, model width, steps and expected result.

## License and contact

Choose [GNU GPL version 3](LICENSE) for royalty-free use, including commercial use under its terms. A separate [commercial license](COMMERCIAL.md) may be agreed with the copyright holder. See [third-party notices](THIRD-PARTY-NOTICES.txt).

[Copyright and contact](AUTHORS.md) · [me@olegfed.ru](mailto:me@olegfed.ru)

Copyright (c) 2026 me@olegfed.ru
