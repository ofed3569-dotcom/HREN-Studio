// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

use super::{ModelEstimate, Network};
use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};

/// A job owns its compute context. Never serialize a machine-specific device
/// in a project or reuse an immediate context on a different worker thread.
#[derive(Default)]
pub(crate) struct Trainer {
    #[cfg(windows)]
    pub(super) gpu: Option<super::gpu::Gpu>,
    #[cfg(windows)]
    auto: bool,
}

const AUTO_MIN_ROWS: usize = 1024;
pub(super) const MAX_GPU_ROWS: usize = 256;
// Every buffer stays within the 128 MiB D3D11 minimum resource-size guarantee.
pub(super) const MAX_RESOURCE_WORDS: usize = 32 * 1024 * 1024;
pub(super) const GPU_RESERVE_BYTES: u64 = 8 * 1024 * 1024;
pub(super) const DESCRIPTOR_BYTES: u64 = 64;
// Keep even very wide models in bounded batches. Individual dispatches are
// tiled more finely in the DirectCompute executor.
const MAX_CHUNK_WORK: usize = 512 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Allocation {
    pub(super) params: usize,
    pub(super) activations: usize,
    pub(super) deltas: usize,
    pub(super) staging: usize,
}

impl Allocation {
    pub(super) fn new(
        params: usize,
        activations_per_row: usize,
        deltas_per_row: usize,
        rows: usize,
    ) -> Result<Self> {
        ensure!(
            params > 0 && activations_per_row > 0 && deltas_per_row > 0 && rows > 0,
            "gpu_size"
        );
        let activations = activations_per_row.checked_mul(rows).context("gpu_size")?;
        let deltas = deltas_per_row.checked_mul(rows).context("gpu_size")?;
        ensure!(
            [params, activations, deltas]
                .iter()
                .all(|&n| n <= MAX_RESOURCE_WORDS),
            "gpu_size"
        );
        Ok(Self {
            params,
            activations,
            deltas,
            staging: params.max(activations),
        })
    }

    pub(super) fn bytes(self) -> u64 {
        (2 * self.params as u64
            + self.activations as u64
            + self.deltas as u64
            + self.staging as u64)
            * 4
            + DESCRIPTOR_BYTES
    }

    pub(super) fn required_bytes(self) -> u64 {
        self.bytes() + GPU_RESERVE_BYTES
    }

    #[cfg(windows)]
    pub(super) fn local_bytes(self) -> u64 {
        self.bytes() - self.staging as u64 * 4
    }

    #[cfg(windows)]
    pub(super) fn contains(self, other: Self) -> bool {
        self.params >= other.params
            && self.activations >= other.activations
            && self.deltas >= other.deltas
            && self.staging >= other.staging
    }
}

/// Largest resource-safe batch satisfying a monotone memory predicate.
pub(super) fn plan_rows(
    params: usize,
    activations: usize,
    deltas: usize,
    requested: usize,
    fits: impl Fn(Allocation) -> bool,
) -> Result<(usize, Allocation)> {
    ensure!(requested > 0, "gpu_size");
    let one = Allocation::new(params, activations, deltas, 1)?;
    ensure!(fits(one), "gpu_memory");
    let mut low = 1;
    let mut high = requested
        .min(MAX_GPU_ROWS)
        .min((MAX_CHUNK_WORK / params).max(1));
    let mut best = one;
    while low < high {
        let midpoint = low + (high - low).div_ceil(2);
        match Allocation::new(params, activations, deltas, midpoint) {
            Ok(allocation) if fits(allocation) => {
                low = midpoint;
                best = allocation;
            }
            _ => high = midpoint - 1,
        }
    }
    Ok((low, best))
}

fn estimate_units(estimate: &ModelEstimate) -> Result<(usize, usize)> {
    let sizes = &estimate.layer_sizes;
    ensure!(
        sizes.len() >= 2
            && sizes.first() == Some(&estimate.inputs)
            && sizes.last() == Some(&estimate.outputs),
        "gpu_size"
    );
    let sum = |slice: &[usize]| {
        slice
            .iter()
            .try_fold(0usize, |total, &n| total.checked_add(n))
            .context("gpu_size")
    };
    let outputs = sum(&sizes[1..])?;
    // The estimate does not need to expose implementation-specific offsets. A
    // conservative plan allows a separate activation and adjoint on any
    // shape-compatible residual hidden transition.
    let extra = sizes
        .iter()
        .skip(2)
        .take(sizes.len().saturating_sub(3))
        .try_fold(0usize, |total, &n| total.checked_add(n))
        .context("gpu_size")?;
    let deltas = outputs.checked_add(extra).context("gpu_size")?;
    Ok((
        estimate.inputs.checked_add(deltas).context("gpu_size")?,
        deltas,
    ))
}

impl Trainer {
    pub(crate) fn prefers_gpu(choice: &Value, rows: usize, params: usize) -> Result<bool> {
        let minimum_work = AUTO_MIN_ROWS * super::BINS * super::HIDDEN;
        if choice.is_null()
            || choice == "cpu"
            || (choice == "auto" && rows.saturating_mul(params) < minimum_work)
        {
            return Ok(false);
        }
        ensure!(choice == "auto" || choice == "gpu", "device");
        Ok(true)
    }

    #[cfg(test)]
    pub(crate) fn select(choice: &Value, rows: usize) -> Result<Self> {
        Self::select_for(choice, rows, super::BINS * super::HIDDEN)
    }

    pub(crate) fn select_for(choice: &Value, rows: usize, params: usize) -> Result<Self> {
        if !Self::prefers_gpu(choice, rows, params)? {
            return Ok(Self::default());
        }
        let auto = choice == "auto";
        #[cfg(windows)]
        match super::gpu::Gpu::open() {
            Ok(gpu) => {
                return Ok(Self {
                    gpu: Some(gpu),
                    auto,
                });
            }
            Err(error) if !auto => return Err(error),
            Err(_) => {}
        }
        if !auto {
            bail!("gpu_unavailable")
        }
        Ok(Self::default())
    }

    pub(crate) fn select_for_model(
        choice: &Value,
        model: &Network,
        rows: usize,
        batch: usize,
    ) -> Result<Self> {
        if !Self::prefers_gpu(choice, rows, model.params())? {
            return Ok(Self::default());
        }
        let auto = choice == "auto";
        #[cfg(windows)]
        match super::gpu::Gpu::open_for_model(model, batch.min(rows).max(1)) {
            Ok(gpu) => {
                return Ok(Self {
                    gpu: Some(gpu),
                    auto,
                });
            }
            Err(error) if !auto => return Err(error),
            Err(_) => {}
        }
        #[cfg(not(windows))]
        let _ = batch;
        if !auto {
            bail!("gpu_unavailable")
        }
        Ok(Self::default())
    }

    pub(crate) fn estimate_gpu(estimate: &ModelEstimate, batch: usize) -> Value {
        #[cfg(windows)]
        if let Ok((activation_units, delta_units)) = estimate_units(estimate)
            && let Some(report) = super::gpu::Gpu::estimate(
                estimate.params,
                activation_units,
                delta_units,
                batch.min(estimate.rows).max(1),
            )
        {
            return report;
        }
        Self::estimate_gpu_on(estimate, batch, &Value::Null)
    }

    /// Recompute a shape estimate against a previously probed adapter, without
    /// constructing another Direct3D device while the wizard compares sizes.
    pub(crate) fn estimate_gpu_on(estimate: &ModelEstimate, batch: usize, probe: &Value) -> Value {
        let available = probe["available"] == true;
        let budget = probe["budgetBytes"].as_u64();
        let requested = batch.min(estimate.rows).max(1);
        let mut required = 0;
        let mut rows = 0;
        if let Ok((activation_units, delta_units)) = estimate_units(estimate) {
            required = plan_rows(
                estimate.params,
                activation_units,
                delta_units,
                requested,
                |_| true,
            )
            .map(|(_, a)| a.required_bytes())
            .unwrap_or(0);
            if available && let Some(budget) = budget {
                match plan_rows(
                    estimate.params,
                    activation_units,
                    delta_units,
                    requested,
                    |a| a.required_bytes() <= budget,
                ) {
                    Ok((count, a)) => {
                        rows = count;
                        required = a.required_bytes();
                    }
                    Err(_) => {
                        required =
                            Allocation::new(estimate.params, activation_units, delta_units, 1)
                                .map(Allocation::required_bytes)
                                .unwrap_or(0);
                    }
                }
            }
        }
        json!({"available":available,"adapter":probe["adapter"],"freeBytes":probe["freeBytes"],
            "budgetBytes":budget,"requiredBytes":required,"batchRows":rows,"fits":rows>0})
    }

    /// Only an automatically selected device can fall back. The caller must
    /// discard the unsuccessful epoch and retry from its prior model state.
    pub(crate) fn fallback_to_cpu(&mut self) -> bool {
        #[cfg(windows)]
        {
            self.auto && self.gpu.take().is_some()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    pub(crate) fn is_gpu(&self) -> bool {
        #[cfg(windows)]
        {
            self.gpu.is_some()
        }
        #[cfg(not(windows))]
        {
            false
        }
    }

    pub(crate) fn adapter() -> Option<String> {
        #[cfg(windows)]
        {
            super::gpu::Gpu::open().ok().map(|g| g.name().to_owned())
        }
        #[cfg(not(windows))]
        {
            None
        }
    }

    pub(crate) fn summary(&self) -> Value {
        #[cfg(windows)]
        if let Some(g) = self.gpu.as_ref() {
            return json!({"device":"gpu","adapter":g.name(),"vram":g.usage(),"bufferBytes":g.bytes()});
        }
        json!({"device":"cpu","adapter":null,"vram":null,"bufferBytes":0})
    }

    pub(crate) fn attach(&self, progress: &mut Value) {
        if let (Some(target), Value::Object(info)) = (progress.as_object_mut(), self.summary()) {
            target.extend(info);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_keeps_small_batches_local_and_rejects_bad_modes() {
        for value in [Value::Null, json!("cpu"), json!("auto")] {
            let report = Trainer::select(&value, 60).unwrap().summary();
            assert_eq!(report["device"], "cpu");
            assert!(report["vram"].is_null());
        }
        for value in [json!("cpu1"), json!(1), json!(false)] {
            assert!(Trainer::select(&value, 1024).is_err());
        }
        #[cfg(not(windows))]
        assert!(Trainer::select(&json!("gpu"), 10).is_err());
        assert!(!Trainer::default().fallback_to_cpu());
    }

    #[test]
    fn allocation_and_adaptive_rows_are_bounded() {
        assert!(Allocation::new(1, usize::MAX, 1, 2).is_err());
        assert!(Allocation::new(MAX_RESOURCE_WORDS + 1, 1, 1, 1).is_err());
        let limit = Allocation::new(1024, 4096, 2048, 7)
            .unwrap()
            .required_bytes();
        let (rows, allocation) =
            plan_rows(1024, 4096, 2048, 256, |a| a.required_bytes() <= limit).unwrap();
        assert_eq!(rows, 7);
        assert_eq!(allocation.required_bytes(), limit);
        assert!(plan_rows(1024, 4096, 2048, 256, |_| false).is_err());
        assert_eq!(
            plan_rows(64, 64, 64, 1024, |_| true).unwrap().0,
            MAX_GPU_ROWS
        );
        assert_eq!(
            plan_rows(MAX_RESOURCE_WORDS, 64, 64, 256, |_| true)
                .unwrap()
                .0,
            16
        );
    }
}
