# HREN Studio v0.4.0 · Public Alpha

Build, train and connect AI experts on your own hardware.

This release focuses on learning quality, additional data sources and interaction between trained experts.

## What's new

- New order-aware text features, a width- and depth-aware stable optimizer policy, reproducible validation and fixed-weight quality measurements after training epochs.
- Self-supervised targets generated from local text, public web pages and captions, numerical sequences, images, frame folders and supported local video files. Labelled image folders can train a numerical image classifier.
- Confirmed feedback can become a new training example for an individual expert. Historical input fingerprints keep training and model-selection exposure visible when datasets change.
- An individual expert or a compatible graph can be tested on a separate dataset. A bounded CPU search can optimize the real graph output against a user-supplied target dataset.
- Independent expert training still supports CPU, GPU and Auto. Existing v1 and v2 network weights and encoding remain readable, while new experts use model version 3.
- Improved the training wizard at high display scaling and excluded software-rendering fallback adapters from the GPU training mode.

The visual sources learn on local pixel neighbourhoods and spatial colour features. The included generator has a bounded word vocabulary. Dedicated semantic image encoders, speech recognition and general-purpose language-model training are separate model-development tasks.

## Try it

Open the application and choose one of the offline demos, or add an expert and select a learning source. Review the training and validation split, actual optimizer step count and resource estimate. Train and inspect the quality history. Connect compatible experts in Builder and test the graph or optimize it against a different goal dataset. Use an untouched final test set for comparison.

- `HREN-Studio-0.4.0-win64.msi` for per-user installation.
- `HREN-Studio-0.4.0-win64.zip` for portable installation.
- `hren-studio-0.4.0-source.zip` for the corresponding source.
- `SHA256SUMS.txt` to verify the downloads.

The Windows builds use Rust, Microsoft Edge WebView2 Runtime and Windows system components. A hardware Direct3D 11 adapter is optional for training. The installer remains unsigned by a trusted publisher certificate.

See [training](training.md), [architecture](architecture.md), [installation](installation.md), [verified measurements](verification.md) and [license inventory](licenses.md).

HREN Studio is available under [GPLv3](../LICENSE), with a separate [commercial licensing option](../COMMERCIAL.md) by agreement with the copyright holder. Contact `me@olegfed.ru`.

Copyright (c) 2026-2027 me@olegfed.ru
