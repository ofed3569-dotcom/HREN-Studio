# Security and privacy

Support is focused on the latest 0.3.x alpha. For a sensitive issue, use GitHub private vulnerability reporting if available or email [me@olegfed.ru](mailto:me@olegfed.ru) with the subject `HREN Studio security`. Start with a short description, affected version and steps that use synthetic data. Keep sensitive details out of public issues. No response deadline is guaranteed.

Studio stores settings and recent project paths under the current Windows user profile. Session checkpoints contain the entire project. Checkpoints persist between restarts. Remove snapshots you no longer need from Home. Test CSVs are read for evaluation only. Session messages are kept in memory. Treat project files as private data. They include training texts, labels, optimizer state and model weights in JSON. Large parameter arrays may be stored as base64-encoded FP32 bytes. That representation is reversible and provides no confidentiality. Exporting an expert excludes training examples, but trained weights, class names and vocabulary can still disclose information about the dataset.

The desktop interface loads bundled assets through a local WebView2 protocol. Studio does not require an account or a hosted inference endpoint. WebView2 is an independently installed system component. Only use trusted local files. Size, architecture, parameter, GPU resource and work limits reduce exposure to malformed or excessively large data. Resource estimates are conservative and use the available memory reported at the time. Recovery from complete exhaustion of system memory or disk space remains uncertain.

The optional [native worker](docs/local-worker.md) runs with the user's permissions. Treat its executable, libraries, reference files and model directories as trusted software. Projects cannot configure executable paths. Never substitute a downloaded executable based on instructions inside a project.

The [Windows installer](docs/installation.md) creates a key scoped to the current Windows user. Other programs running as this user may also access the key. The local certificate cannot establish publisher trust or protect project files. Leave it out of the trusted root and trusted publisher stores. This alpha is unsigned. Keep MSI logs private because they may include account details and local paths.

Before sharing a screenshot or report, remove personal identifiers, training content and local file paths. Use a copy of the bundled synthetic dataset to reproduce an issue where possible.
