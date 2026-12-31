# HREN Studio v0.3.0 · Public Alpha

Build, train and connect AI experts on your own hardware.

This release makes the model architecture a choice at expert creation. Configure a dense MLP or residual MLP, select Tanh, ReLU or Leaky ReLU, and choose the number and width of hidden layers. The resource estimate uses the selected dataset schema, model shape, available system memory and compatible GPU budget before allocating the model.

## What's new

- Select 1–32 hidden layers, with 1–32,768 units per layer. Residual MLPs require two or more equal-width hidden layers. The model parameter count is computed from all consecutive layer dimensions.
- Choose CPU, GPU or Auto. DirectCompute uses dynamically sized reusable buffers, bounded dispatch tiles and adaptive physical batches. Each logical optimizer update still includes its entire configured group of rows.
- Review estimated RAM, model and project file size, GPU budget and estimated work before training. Use a preset, a custom layer list or the hardware-informed suggestion.
- Save larger weights and optimizer arrays in a lossless packed FP32 representation. Continue training or export the same expert independently. Existing version 1 networks retain their original format.
- Observe real processed rows within an epoch. Stop and checkpoint at the last complete epoch. Auto mode can retry an unsuccessful GPU epoch on CPU.
- Compose experts through named values or text, use explicit recurrent memory, and set a per-expert reply token limit of 1–64 in text flows. The original classification, ensemble, mixture and HREN demos remain available.

On a Ryzen 5 2600 and GTX 1050 Ti, an 8,404,993-parameter numerical expert completed a real SGD epoch on two synthetic rows. The CPU and GPU weights agreed to a maximum absolute difference of 3.73 × 10⁻⁹. A separate application-service test trained 512-unit dense and 384-unit residual experts, connected their signals, exported weights and saved/reopened the project. The six-round numerical demo again returned normalized MAE 0.02589, and the learned text chain matched all nine held-out actions. These are small, controlled tests. See [measurements and reproduction](verification.md).

## Downloads

Use Windows 11 x64 with the Microsoft Edge WebView2 Runtime.

- `HREN-Studio-0.3.0-win64.msi` for a per-user installation with a local installation identity.
- `HREN-Studio-0.3.0-win64.zip` for a portable installation. Extract all files.
- `hren-studio-0.3.0-source.zip` for the corresponding source.
- `SHA256SUMS.txt` verifies these downloads.

The installer and application are unsigned. The per-user certificate verifies access to the installation's local key. See [installation and recovery](installation.md).

## Alpha scope

The built-in model family supports dense and residual MLPs with verified CPU and DirectCompute training. The parameter limit is 33,554,432 per expert, subject to resource admission. DirectCompute uses the portable 128 MiB per-resource bound and the available adapter budget. Larger model shapes or batch settings may require CPU or a reduced configuration. Hardware performance and driver compatibility outside the verified GTX 1050 Ti require additional measurements.

Graph inference is performed on CPU. Numerical fields use the range [-1, 1]. Text generation works within its learned vocabulary (up to 256 tokens) and configured output limit. Recurrent state is per request and execution and evaluation have finite work budgets. Import accepts the exported Studio expert format. General-purpose language modeling, arbitrary external architectures and distributed training are additional development areas.

A project includes its model weights and training rows. Keep independent copies when comparing training strategies. Version 0.3.0 can load legacy version 1 networks and previous Studio projects. The old 0.2.0 project format was tested by loading a real saved project and verifying the unchanged legacy model encoding. New version 2 networks, packed parameter arrays and reply limits require a compatible Studio version.

[Build instructions](build.md) · [Measured results](verification.md) · [Walkthrough](hren-flow.md) · [Contributing](../CONTRIBUTING.md)

## GPLv3 + Commercial License

Choose [GNU GPLv3](../LICENSE) for royalty-free use under its terms. A separate [commercial license](../COMMERCIAL.md) can be agreed with the copyright holder.

Copyright (c) 2026 me@olegfed.ru
