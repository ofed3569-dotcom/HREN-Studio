
# HREN Studio v0.2.0 · Public Alpha

Build, train and connect AI experts on your own hardware.

This release introduces independently trained numerical and text specialists that exchange real named signals or generated text in one executable graph. A memory node supplies the previous round's values so that experts can refine a result over several bounded iterations.

## What's new

- Train text classifiers, numerical signal classifiers, numerical regressors and small next-word generators on separate UTF-8 CSV datasets.
- Choose CPU, GPU or Auto and a hidden width of 32, 64, 128 or 256 units. Compatible Direct3D 11 hardware uses the same FP32 training path across GPU vendors.
- Connect experts with different tasks using named values and text. Merge disjoint fields, route by a text rule and use explicit memory for recurrent feedback.
- Compare graph variants on held-out examples with numerical MAE/RMSE, exact text matching or categorical scores.
- Try the thermal-control network and the learned message-to-action chain. The previous help desk classifiers and dense mixture remain available.

Both new demos were trained and executed on a Ryzen 5 2600 and a GTX 1050 Ti. The six-round numerical graph achieved MAE 0.02589 on 24 separately generated inputs. The learned text chain matched all nine held-out actions. These measurements describe the bundled synthetic experiments.

## Downloads

Use Windows 11 x64 with the Microsoft Edge WebView2 Runtime.

- `HREN-Studio-0.2.0-win64.msi` for a per-user installation with a local installation identity.
- `HREN-Studio-0.2.0-win64.zip` for a portable installation. Extract all files.
- `hren-studio-0.2.0-source.zip` for the corresponding source.
- `SHA256SUMS.txt` verifies these downloads.

The installer and application are unsigned. The per-user certificate verifies access to the installation's local key. See [installation and recovery](installation.md).

## Alpha scope

The built-in models are compact single-hidden-layer networks. Numerical fields use the range [-1, 1], and learned text generation works within its training vocabulary and token limit. Recurrent state is per request, and the graph enforces iteration, work and memory limits. Import accepts the Studio expert format. Arbitrary external model families and distributed training are future extensions. The external inference worker has its own hardware and model requirements.

Projects contain their current model weights and training rows. Keep independent copies when comparing training strategies. Version 0.2.0 can load version 0.1.0 project and expert files. Keep an original copy before saving projects using the new kinds or recurrent graphs.

[Build instructions](build.md) · [Measured results](verification.md) · [Walkthrough](hren-flow.md) · [Contributing](../CONTRIBUTING.md)

## GPLv3 + Commercial License

Choose [GNU GPLv3](../LICENSE) for royalty-free use under its terms. A separate [commercial license](../COMMERCIAL.md) can be agreed with the copyright holder.

Copyright (c) 2026 me@olegfed.ru
