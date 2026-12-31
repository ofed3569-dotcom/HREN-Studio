# Changelog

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

Projects and exported classifiers use format version 1. Earlier research workspaces and adapter files have a separate format.
