# Changelog

## 0.5.0 · Public Alpha

- Added optional local DeiT Tiny inference in Rust, fixed-revision weight verification and JSON export of the class token and all 196 spatial tokens.
- Added four visual training sources for class folders, masked images, ordered frames and sampled video. The existing RGB modes remain available offline without weights.
- Increased the numeric input and regression output limits to 192 fields. Playground can load a photo for a compatible expert or graph, including an imported expert.
- Added cancellable visual dataset preparation, numerical reference checks and CPU/GPU integration tests for training, graph composition and reopening saved projects.

## 0.4.0 · Public Alpha

- Added versioned order-aware signed text features and a stable update policy for new independent training plans; legacy models retain their original encoding and checkpoint behaviour.
- Added deterministic held-out validation, fixed-weight assessment, learning history, feature-based exposure checks and standalone expert test-set evaluation.
- Added data sources for self-supervised text continuation, public web pages and captions, numerical sequences, local photographs, ordered frames and local video. Visual classification uses class-labelled image folders. Visual learning uses explicit pixel and spatial features.
- Added confirmed feedback training, retaining other local examples, and bounded optimization of the executed graph against a shared target dataset.
- Added workload-based training presets, seed and effective learning-rate reporting, data preview and actual quality metrics in English and Russian.
- Added Windows native HTTPS, image and video ingestion with resource and access limits and extended engine, UI and integration tests.
- Kept training wizard actions visible at high display scaling and excluded Microsoft software-rendering fallback adapters from the GPU training mode.

## 0.3.0 · Public Alpha

- Added user-selectable dense and residual multilayer experts with Tanh, ReLU and Leaky ReLU, custom layer widths and up to 32 hidden layers.
- Added exact parameter counts, live RAM and GPU budget estimates, project and model size estimates, and hardware-informed architecture suggestions before allocation.
- Replaced fixed-width GPU kernels and fixed buffers with checked dynamic DirectCompute buffers, layer dispatch tiling and adaptive physical batch sizes.
- Added compact lossless f32le storage for larger weight and optimizer arrays. Legacy network version 1 remains readable and retains its original representation.
- Added progress within an epoch and cancellation that preserves the last completed epoch. Auto mode can retry an unsuccessful GPU epoch on CPU.
- Added configurable reply token limits in typed text graphs and bounded inference/evaluation work for larger experts.
- Extended numerical equivalence, resource rejection, saved-model and end-to-end architecture tests. Existing classifier and HREN flow demos remain available.

## 0.2.0 · Public Alpha

- Added independently trainable numeric regression, numeric classification and bounded learned text generators alongside the original text classifiers.
- Added selectable hidden widths, variable-shape DirectCompute kernels and work-based hardware selection using DXGI budget information.
- Added named numeric and text connections, explicit channel merging, multi-input composition and synchronous recurrent memory with configurable round limits.
- Added two offline demos with separate expert datasets and independent test sets.
- Added per-round execution traces, numerical and text results, and evaluation of compatible variants with MAE/RMSE, exact-text matches or classification metrics.
- Kept the original project format, classifier templates and optional dense mixture compatible with previous saves.
- Increased model and project file allowances with shape and admission checks for the new model capacities.
- Added CPU/GPU equivalence and composition tests, extended the desktop preview and added an optional previous-version MSI upgrade check.

## 0.1.0 · Public Alpha

- Replaced the research landing screen with project creation, recent projects and an offline help desk demo.
- Added independently trainable word, character and hybrid text classifiers, CSV loading and model import and export.
- Added a typed graph editor with five executable templates, undo and redo, automatic connections, layout and validation.
- Added single-model comparison, routing traces, timing and working-set reporting.
- Added versioned local project files, epoch checkpoints and training recovery.
- Added English and Russian UI, light and dark themes and an optional local inference worker.
- Added the GPLv3 text, copyright and third-party notices to Settings → About HREN Studio.
- Separated presentation state from views, desktop communication and the Rust application service.
- Added automated checks for the engine, graph editor, view model, Windows builds and release packages.
- Added six named graph variants per project, separate test data, accuracy, macro F1 and confusion matrices.
- Added optional joint training of a dense neural gate and 2–8 classifiers, including per-message gate weights.
- Added an offline next-word reply model for the bilingual help desk example.
- Separated local checkpoints by editing session and retained recovery of older snapshots.
- Added CPU, GPU and Auto training modes, including DirectCompute kernels for standalone experts and dense mixtures.
- Added a per-user Windows installer with a local account identity, repair and removal.
- Added ZIP and MSI verification, optional publisher signing and Windows renderer and installation tests in CI.

Projects retain envelope format 1 with optional learning history. Exported experts accept network versions 1 and 2, and use version 3 for the new encoding and stable update policy. Earlier research workspaces and adapter files have a separate format.
