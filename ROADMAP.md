# Roadmap

## Before publishing the first release

- Confirm the application license and the distribution terms for inherited code, native components and third-party notices.
- Run the Windows workflow in a clean hosted build environment. Verify installation under a standard user account on a fresh machine.
- Have first-time users complete an experiment without a walkthrough. Record which steps need help.

## Next experiments

1. Save named graph variants with the same model snapshots. Compare them on a held-out CSV with per-class metrics and repeatable splits.
2. Add checkpoint management with explicit locations and retention limits. Improve cancellation granularity on large datasets.
3. Test additional CPU and GPU backends on the same fixtures, including out-of-memory recovery and reference error thresholds.
4. Evaluate portable model formats with explicit label and feature contracts. Keep inference compatibility separate from training support.

No delivery dates or quality gains are assumed.
