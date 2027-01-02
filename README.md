
# HREN Studio

**Build, train and connect AI experts on your own hardware.** An open visual AI experimentation platform with a Rust core.

[Русский](README.ru.md) · [HREN walkthrough](docs/media/hren-demo.mp4) · [Website](https://ofed3569-dotcom.github.io/HREN-Studio/) · [Windows installation](docs/installation.md) · [Training guide](docs/training.md) · [Test results](docs/verification.md)

![An executed recurrent network in HREN Studio 0.4.0 with independently trained specialists and a memory node](docs/media/v040-network-active.png)

Train neural experts on separate datasets and choose each model's architecture and capacity for your hardware. Connect their text or named numerical outputs to other experts. Add a memory node to refine a result over several rounds. The included demos run offline on a CPU or a compatible GPU.

**v0.5.0 · Public Alpha** · **[GPLv3](LICENSE) + [Commercial License](COMMERCIAL.md)**

## First experiment

1. On Home choose **HREN network demo**. Four networks learn heat, energy budget, cooling and assessment from separate synthetic datasets.
2. Select **Test graph**, then **Run test**. Inspect the final risk and margin values, and the signals passed between experts during six rounds.
3. Open Builder and save a variant with fewer rounds. Evaluate both graphs on the separate test set in Playground.
4. Try **Text flow demo** from Home. One independently trained text expert identifies the intent, and another generates an action from that text.

[Full walkthrough and datasets](docs/hren-flow.md) · [Numerical result](docs/media/network-result.png) · [Text result](docs/media/text-flow-result.png)

## Train your own experts

**Start from a photo or a video.** The optional [DeiT Tiny visual tokenizer](docs/vision.md) computes 196 spatial tokens per image. Train a classifier from class folders, learn from masked photos or predict the next frame's features. Connect the resulting 192-component signals to other experts. Processing stays local after a one-time 22.9 MB download or file import. The encoder runs on the CPU. Expert training supports CPU and GPU.

| Expert | Receives | Produces |
|---|---|---|
| Text classifier | Text | Class probabilities |
| Signal classifier | Named numbers | Class probabilities |
| Signal regression | Named numbers | Named numbers |
| Text generator | Text | Learned short response |

Create a project, choose **Add Expert**, select the type and use a labelled dataset or a self-supervised source. Studio can generate learning targets from text files, open web text, subtitles, numerical sequences, photos, frame sequences and supported local video files. It can also learn simple image classes from labelled folders. In the training profile, choose a dense or residual MLP, 1–32 hidden layers with 1–32,768 units each, and a tanh, ReLU or Leaky ReLU activation. Residual MLPs require at least two hidden layers of equal width. The model limit is 32 Mi parameters (33,554,432). RAM, file size and GPU resource limits may further constrain the selected architecture.

The [training profile](docs/media/v040-training-estimate.png) shows an estimate of parameters, model and training memory, file size, project size and GPU budget before learning. Select a capacity preset, enter your own layer widths or apply the suggested architecture if one is available. Choose Auto, CPU or GPU. Train an existing expert further using its current architecture and weights, or create another expert to compare architectures.

Attach experts to the graph and connect output field names to matching inputs. Each expert can keep learning independently. The expert wizard shows training and held-out validation sizes, effective learning rate and optimizer steps. Inspect measured quality after each epoch and teach an individual expert with a confirmed correction. A graph can also be optimized on a user-supplied target dataset using a bounded CPU objective search.

[Training modes and input formats](docs/training.md#self-supervised-sources-and-feedback) · [Measuring quality](docs/training.md#validation-and-independent-testing) · [Learning screenshots](docs/screenshots.md#version-040)

- **Interacting networks.** Fan-in, hierarchical composition, named signal merging, text chains and recurrent feedback through explicit memory. Each request starts with zero memory and executes a bounded number of rounds.
- **Ensembles and mixtures.** The original classifier templates remain available. Compare mean, voting, a keyword route and an optional jointly trained dense neural gate.
- **Reproducible experiments.** Compare up to six graph variants on an independent test set. See accuracy and F1, numerical MAE/RMSE, or exact text matches for the selected task.
- **Local workflow.** Export one expert or save a project with its model weights, optimizer state, graph and datasets. Larger parameter and optimizer arrays use lossless packed FP32 storage. Recover a training checkpoint and continue on another supported device.
- **Training devices.** CPU reference implementation and a hardware-only Direct3D 11 compute path. Auto considers dataset and model size and the GPU's memory budget. [Requirements and device selection](docs/training.md#training-device).

## Quick start

On Windows 11 x64, [download v0.5.0](https://github.com/ofed3569-dotcom/HREN-Studio/releases/tag/v0.5.0) and check the package SHA-256 digest using `SHA256SUMS.txt`.

- **Installer** — run `HREN-Studio-0.5.0-win64.msi` and open HREN Studio from Start. Setup creates a local certificate for your Windows profile. [How the installation identity works](docs/installation.md).
- **Portable** — extract `HREN-Studio-0.5.0-win64.zip`. Run `HREN-Studio.exe` alongside `WebView2Loader.dll`.

The installer and application are unsigned. The matching source archive is `hren-studio-0.5.0-source.zip`.

To build from source, install stable Rust, Clippy, rustfmt and the tools for your Windows target. In PowerShell 7 run the following command at the repository root.

```powershell
./scripts/check-windows.ps1 -Smoke
```

[Build guide](docs/build.md) · [Create an expert](docs/experts.md) · [Bilingual interface screenshots](docs/screenshots.md)

### Hardware

Windows 11 x64 and Microsoft Edge WebView2 Runtime. GPU training uses DirectCompute Shader Model 5.0 on a hardware adapter with Direct3D feature level 11.0 or above. NVIDIA, AMD and Intel adapters can be selected by the same hardware path when their drivers support these capabilities. The CPU path works without a dedicated GPU. Python, PyTorch, CUDA and model downloads are unnecessary for the included trainable experts. Hardware execution in v0.3.0 was verified on a GTX 1050 Ti, including an independently trainable expert with more than eight million parameters. See the [version-specific measurements and remaining checks](docs/verification.md).

## Measured training improvements (v0.4.0)

A regression expert with 4,096 ReLU hidden units previously saturated its output after a single Adam update. The stable update policy reduced MSE from 0.24950 initially to 0.00935 after 32 updates on the same one-row fixture. A self-supervised numerical sequence reduced held-out MSE from 0.89987 after the first epoch to 0.00770 after 60 epochs. The new corpus, image, frame and local-video training flows ran on CPU and on the GTX 1050 Ti. See the [complete fixtures and results](docs/verification.md#version-040).

## Earlier hardware measurements (v0.3.0)

On a GTX 1050 Ti, an **8,404,993-parameter** dense expert completed a real SGD epoch on two synthetic examples. The equivalent Ryzen 5 2600 CPU result agreed with GPU training to a maximum absolute weight difference of 3.73 × 10⁻⁹. The CPU epoch took 153.11 ms and the GPU epoch took 210.19 ms after 193.37 ms of separate device setup.

The original six-round numerical demo was retested on both devices and achieved MAE 0.02589 across two normalized output fields on 24 separate examples. The learned text chain matched 9/9 test responses. These are reproducible, small synthetic fixtures. The large-architecture test establishes a feasible update and numerical agreement, not generalization or a performance ranking across modern GPUs.

[Measurements, actual memory and reproduction](docs/verification.md)

## Architecture and limits

HREN stands for *Hierarchical Recurrent Expert Network*. An expert is a separately trainable neural network with a defined input and output contract. The flow executor moves actual values and text between experts, updates memory simultaneously between rounds and records a trace. The legacy ensemble executor retains its original probability semantics.

The core uses dense and residual MLPs with configurable hidden layers and FP32 calculations. Numerical inputs and outputs use the range [-1, 1]. Text generation is greedy next-word prediction with a vocabulary of up to 256 tokens. In Builder, graphs containing reply experts have a configurable reply limit of 1–64 generated tokens per expert, with 64 as the default. These experts support controlled, supervised tasks. General-purpose language modeling and training arbitrary external architectures require additional model implementations.

The app uses MVVM, has English and Russian interfaces and light and dark themes. Rust owns project state, training and graph evaluation. The view model owns desktop commands and rendering state. [Architecture](docs/architecture.md) · [Resource limits](docs/training.md#limits) · [Adding a module](docs/modules.md) · [CI](.github/workflows/ci.yml)

## Participate

Read the [roadmap](ROADMAP.md), [contribution guidance](CONTRIBUTING.md) and [security notes](SECURITY.md). Use synthetic or public data in issues. Report the task, selected device, architecture and layer widths, steps and expected result.

## License and contact

Choose [GNU GPL version 3](LICENSE) for royalty-free use, including commercial use under its terms. A separate [commercial license](COMMERCIAL.md) may be agreed with the copyright holder. See [third-party notices](THIRD-PARTY-NOTICES.txt).

[Copyright and contact](AUTHORS.md) · [me@olegfed.ru](mailto:me@olegfed.ru)

Copyright (c) 2026-2027 me@olegfed.ru
