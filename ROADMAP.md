
# Roadmap

The current alpha supports independent trainable text and signal experts, typed graph composition, learned text response chains, bounded recurrent feedback, classifier ensembles and dense mixtures. See [measurements and remaining checks](docs/verification.md).

## Release validation

- Repeat hardware tests on additional NVIDIA, AMD and Intel adapters and drivers. Measure different model widths, dataset sizes and batch settings to refine Auto selection.
- Exercise the desktop under a standard account on a fresh Windows installation. Observe first-time users creating a numerical or text flow, including native dialogs and mouse gestures.
- Verify a publisher-signed build when a trusted code-signing certificate is available.

## Next experiments

1. Store independent weight snapshots for reproducible graph comparisons and export evaluation tables.
2. Expand model and signal contracts so that externally trained compatible experts can join the same graph. Test any adapter-training path on its own supported CPU/GPU backend before claiming compatibility.
3. Improve numerical dataset preparation and safe checkpoint retention.
4. Evaluate recurrent graphs on larger independently prepared tasks and compare learned state updates and routing policies.

No delivery dates or quality gains are assumed.
