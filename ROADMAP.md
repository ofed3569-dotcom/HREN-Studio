
# Roadmap

The current alpha supports independent text and signal experts, configurable architectures, self-supervised data preparation, verified feedback, validation and bounded graph-level goal optimization. Local media sources use explicit visual features and temporal pixel prediction. See [measurements and remaining checks](docs/verification.md).

## Release validation

- Repeat hardware tests on additional NVIDIA, AMD and Intel adapters and drivers. Measure combinations of family, activation, layer widths and depth, dataset size and batch settings to refine resource estimates and Auto selection.
- Exercise the desktop under a standard account on a fresh Windows installation. Observe first-time users creating a numerical or text flow, including native dialogs and mouse gestures.
- Verify a publisher-signed build when a trusted code-signing certificate is available.

## Next experiments

1. Store independent weight snapshots for reproducible graph comparisons and export evaluation tables.
2. Expand model and signal contracts so that externally trained compatible experts can join the same graph. Test any adapter-training path on its own supported CPU/GPU backend before claiming compatibility.
3. Add a dedicated visual-embedding input contract and optional frozen image encoders, including investigation of Qwen4 visual encoder/projector checkpoints with a separately verified local runtime. Measure memory and feature agreement before supporting a specific checkpoint.
4. Evaluate recurrent graphs on larger independently prepared tasks and compare learned state updates and routing policies. Extend validation checkpoint selection, vocabulary capacity and sequence architectures.

No delivery dates or quality gains are assumed.
