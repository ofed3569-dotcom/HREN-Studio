# Roadmap

## First public alpha

The alpha supports local classifiers, a jointly trained dense mixture, six named topologies per project, test-set evaluation, a limited help desk chat and recovery by session. See [measurements and remaining checks](docs/verification.md).

## Release validation

- Confirm the three hosted jobs after the first push. Exercise the desktop under a standard account on a fresh Windows installation.
- Test native dialogs and mouse gestures at Windows display scales of 100%, 125% and 150%. Ask first-time users to complete an experiment without a walkthrough.
- Verify a signed build when a trusted code-signing certificate is available.

## Next experiments

1. Store independent weight snapshots for graph comparisons and export evaluation tables.
2. Support named checkpoint locations and optional retention limits.
3. Test additional GPU vendors and Windows drivers, measure the effect of batch size and refine automatic device selection.
4. Explore model interchange with an explicit feature and label contract.

No delivery dates or quality gains are assumed.
