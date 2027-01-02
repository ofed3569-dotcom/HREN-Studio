# HREN Studio v0.5.0 · Public Alpha

Train a visual expert from folders of photos, connect it to other experts and test the graph with a new image. This pre-release adds a local visual tokenizer for Windows x64.

## What's new

- **Four data sources.** Learn classes from named folders, restore the representation of a partially masked image or predict the next frame's features from ordered photos or local video.
- **Visual tokens.** Export 196 patch vectors and the global class token as JSON. Each vector has 192 components. Experts share the normalized class token through named signals.
- **Local control.** Import the verified DeiT Tiny checkpoint from disk or download it once from Hugging Face (22.9 MB). No images or videos are uploaded. The original RGB modes and demos still work without the checkpoint.
- **Playground.** Load a photo for a trained expert or compatible graph. Inspect predictions and compare stages. Stop dataset preparation without losing the previous selection.

## First experiment

Put photographs of two different objects in two named subfolders. In **Experts → Add Expert → Signal classifier**, expand **DeiT Tiny visual encoder** on the data step, install the weights and choose **Class folders**. Train on the parent folder. In Playground, try an image that you kept out of training. [Visual training guide in English and Russian](vision.md).

The frozen encoder runs on the CPU. The smaller experts support CPU, GPU and Auto. These models predict classes and numeric features. The tokenizer does not generate captions or images.

The reference check compared all 37,824 output values against an independent double-precision implementation. Mean absolute error was 0.00000257. Tests covered CPU and GTX 1050 Ti expert training, 28 video frames, graph execution and project reopening. [Scope and measurements](verification.md#version-050).

## Downloads

- `HREN-Studio-0.5.0-win64.msi` installs for the current Windows user.
- `HREN-Studio-0.5.0-win64.zip` runs from an extracted folder.
- `hren-studio-0.5.0-source.zip` contains the corresponding source.
- `SHA256SUMS.txt` lists the SHA-256 digest of each package.

Windows 11 x64 and Microsoft Edge WebView2 Runtime are required. The application and installer are unsigned. The per-user installation certificate identifies the installation. It is separate from publisher signing. Save a copy of older projects before editing them. Earlier versions cannot read 192-field models.

[Installation](installation.md) · [Training](training.md) · [Architecture](architecture.md) · [Model and dependency licenses](licenses.md)

HREN Studio is available under [GPLv3](../LICENSE) with a separate [commercial licensing option](../COMMERCIAL.md). Contact `me@olegfed.ru`.

Copyright (c) 2026-2027 me@olegfed.ru
