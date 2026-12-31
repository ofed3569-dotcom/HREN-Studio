# HREN Studio v0.1.0 · Public Alpha

Build, train and connect AI experts on your own hardware.

This public alpha lets you train small neural text classifiers on a Windows PC and turn them into an executable graph. Start with **Try Demo**. Three experts learn from 60 synthetic support messages. Run a query, compare the result with a single expert and follow the active paths in Builder.

## What you can try

- Choose **Auto**, **CPU** or **GPU** in Settings or while training. On the 60-row demo, CPU was faster than the GTX 1050 Ti.
- Train on your own labeled CSV and add another expert without retraining the first.
- Connect experts in a chain, run them in parallel, route by keyword or build a hierarchy of aggregators.
- Compare probability averaging with voting. Inspect class scores, active parameter counts and graph execution time.
- Save up to six graph variants. Compare them on a separate CSV with macro F1 and a confusion matrix.
- Train a neural gate and 2–8 parallel experts together. Inspect the weight assigned to each expert.
- Try the small English and Russian reply generator for the sample help desk.
- Save and reopen a project, resume from an epoch checkpoint or export one classifier without its training rows.
- Switch between English and Russian and between light and dark themes.

## Getting started

Use Windows 11 x64 with the Microsoft Edge WebView2 Runtime installed. Run [the per-user installer](installation.md) `HREN-Studio-0.1.0-win64.msi` to create a local certificate for this Windows account. For the portable edition, download `HREN-Studio-0.1.0-win64.zip`, extract the whole folder and open `HREN-Studio.exe`. Keep `WebView2Loader.dll` next to it. The installer and application are unsigned. The local certificate only verifies access to this installation's key.

For the matching source, use `hren-studio-0.1.0-source.zip`. Compare your downloads with `SHA256SUMS.txt` and follow the [build guide](build.md). The demo runs locally without Python, CUDA or external weights. [Watch the walkthrough](media/demo.mp4) or [create an expert](experts.md).

## Scope

The graph classifies text. A dense mixture runs every connected expert. Saved variants share the current weights. The sample chat produces short replies for three topics and cannot look up real orders or remember earlier messages. Larger language models require a separately installed compatible worker and model files. Cycles, arbitrary language model imports and distributed training are outside this release.

Projects and checkpoints contain training data. Use synthetic examples in public reports. See [known limits and measurements](verification.md) and [contribution guidance](../CONTRIBUTING.md).

## GPLv3 + Commercial License

[GNU GPLv3](../LICENSE) permits commercial use without royalties under its terms. A separate [commercial license](../COMMERCIAL.md) is available by agreement for other distribution terms.

Copyright (c) 2026 me@olegfed.ru
