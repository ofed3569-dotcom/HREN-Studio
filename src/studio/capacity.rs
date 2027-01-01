// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Estimate an expert before creating large weight and optimizer arrays. A
//! recommendation is a resource/work heuristic, not a model-quality claim.
use super::request::number;
use crate::{
    network::{Activation, Architecture, Config, Family, ModelEstimate, Trainer},
    project::{
        FILE_LIMIT, MODEL_FILE_LIMIT, PROJECT_DATA_LIMIT, Project, check_memory,
        dataset_storage_bound, expert_storage_bound,
    },
    system,
};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};

const MIB: usize = 1024 * 1024;

pub(super) fn spec(v: &Value) -> Result<Architecture> {
    let architecture = if v["architecture"].is_null() {
        let width = if v["width"].is_null() {
            32
        } else {
            number(&v["width"])? as usize
        };
        Architecture {
            family: Family::Dense,
            activation: Activation::Tanh,
            layers: vec![width],
        }
    } else {
        serde_json::from_value(v["architecture"].clone()).context("architecture")?
    };
    architecture.validate().context("architecture")?;
    Ok(architecture)
}

pub(super) struct Budget {
    project_storage: usize,
    project_data: usize,
    project_ram: usize,
    data_bytes: usize,
    available_ram: Option<u64>,
}

impl Budget {
    pub(super) fn with_validation(
        project: &Project,
        replacing: Option<u32>,
        data: &[crate::network::Sample],
        validation: &[crate::network::Sample],
    ) -> Result<Self> {
        let (mut project_storage, mut project_data) = project.storage_bound()?;
        if let Some(id) = replacing {
            let old = project.by_id(id)?;
            let old_data = dataset_storage_bound(&old.data)?.saturating_add(
                old.learning
                    .as_ref()
                    .map(|state| dataset_storage_bound(&state.validation))
                    .transpose()?
                    .unwrap_or(0),
            );
            project_storage = project_storage
                .saturating_sub(expert_storage_bound(old.model.params()))
                .saturating_sub(old_data);
            project_data = project_data.saturating_sub(old_data);
        } else {
            project.next_id()?;
        }
        let data_bytes =
            dataset_storage_bound(data)?.saturating_add(dataset_storage_bound(validation)?);
        Ok(Self {
            project_storage: project_storage.saturating_add(data_bytes),
            project_data: project_data.saturating_add(data_bytes),
            project_ram: project.working_bytes(),
            data_bytes,
            available_ram: system::available(),
        })
    }

    pub(super) fn evaluate(
        &self,
        estimate: &ModelEstimate,
        config: &Config,
        device: &Value,
        probe: Option<&Value>,
    ) -> Result<Admission> {
        ensure!(
            device.is_null() || matches!(device.as_str(), Some("cpu" | "gpu" | "auto")),
            "device"
        );
        let batch = config
            .batch
            .saturating_mul(config.accumulation)
            .min(estimate.rows)
            .max(1);
        let gpu = match probe {
            Some(snapshot) => Trainer::estimate_gpu_on(estimate, batch, snapshot),
            None => Trainer::estimate_gpu(estimate, batch),
        };
        let gpu_fits = gpu["fits"] == true;
        let work = (estimate.params as u64).saturating_mul(estimate.rows as u64);
        let uses_gpu = Trainer::prefers_gpu(device, estimate.rows, estimate.params)?
            && (device == "gpu" || gpu_fits);
        let gpu_rows = gpu["batchRows"]
            .as_u64()
            .unwrap_or(1)
            .clamp(1, batch as u64) as usize;
        let rows = if uses_gpu { gpu_rows } else { 1 };
        let model_bytes = estimate.params.saturating_mul(12);
        let storage_bytes = expert_storage_bound(estimate.params);
        let project_bytes = self.project_storage.saturating_add(storage_bytes);
        // Include the cloned project, transactional epoch/model and optimizer,
        // gradient, dense inputs/activations, GPU staging and checkpoint encode.
        let units = estimate
            .activation_units
            .saturating_mul(2)
            .saturating_add(estimate.inputs)
            .saturating_add(estimate.outputs);
        let batch_bytes = units.saturating_mul(rows).saturating_mul(16);
        let staging = if uses_gpu {
            usize::try_from(gpu["requiredBytes"].as_u64().unwrap_or(0)).unwrap_or(usize::MAX)
        } else {
            0
        };
        let training_ram = (96 * MIB)
            .saturating_add(self.project_ram.saturating_mul(3))
            .saturating_add(model_bytes.saturating_mul(4))
            .saturating_add(estimate.params.saturating_mul(8))
            .saturating_add(self.data_bytes.saturating_mul(2))
            .saturating_add(batch_bytes)
            .saturating_add(staging);
        Ok(Admission {
            model_bytes,
            storage_bytes,
            project_bytes,
            training_ram,
            ram_available: self.available_ram,
            fits_ram: check_memory(self.available_ram, training_ram).is_ok(),
            fits_project: storage_bytes <= MODEL_FILE_LIMIT
                && project_bytes <= FILE_LIMIT
                && self.project_data <= PROJECT_DATA_LIMIT,
            gpu,
            work,
            uses_gpu,
            explicit_gpu: device == "gpu",
        })
    }
}

pub(super) struct Admission {
    model_bytes: usize,
    storage_bytes: usize,
    project_bytes: usize,
    training_ram: usize,
    ram_available: Option<u64>,
    fits_ram: bool,
    fits_project: bool,
    gpu: Value,
    work: u64,
    uses_gpu: bool,
    explicit_gpu: bool,
}

impl Admission {
    fn fits(&self) -> bool {
        self.fits_ram && self.fits_project && (!self.explicit_gpu || self.gpu["fits"] == true)
    }

    pub(super) fn admit(&self) -> Result<()> {
        ensure!(self.fits_project, "size");
        if self.explicit_gpu {
            ensure!(self.gpu["available"] == true, "gpu_unavailable");
            ensure!(self.gpu["fits"] == true, "gpu_memory");
        }
        ensure!(self.fits_ram, "memory");
        Ok(())
    }

    pub(super) fn gpu_report(&self) -> &Value {
        &self.gpu
    }

    pub(super) fn report(&self, architecture: &Architecture, estimate: &ModelEstimate) -> Value {
        json!({
            "architecture":architecture,"inputs":estimate.inputs,"outputs":estimate.outputs,
            "rows":estimate.rows,"params":estimate.params,"modelBytes":self.model_bytes,
            "storageBytes":self.storage_bytes,"trainingRamBytes":self.training_ram,
            "ramAvailableBytes":self.ram_available,"fitsRam":self.fits_ram,
            "projectBytes":self.project_bytes,"projectLimitBytes":FILE_LIMIT,
            "fitsProject":self.fits_project,"gpu":self.gpu,"fits":self.fits(),"work":self.work,
            "estimatedDevice":if self.uses_gpu {"gpu"} else {"cpu"},
            "limits":{"width":crate::network::MAX_WIDTH,"layers":crate::network::MAX_LAYERS,
              "params":crate::network::MAX_PARAMS,"modelBytes":MODEL_FILE_LIMIT}
        })
    }
}

/// Choose among practical presets using actual admission and a conservative
/// parameter-row work target. The user can freely select any supported custom
/// shape, including ones larger or slower than this suggestion.
pub(super) fn suggested(
    budget: &Budget,
    architecture: &Architecture,
    estimate: &ModelEstimate,
    config: &Config,
    device: &Value,
    probe: &Value,
) -> Option<Architecture> {
    let dense: &[&[usize]] = &[
        &[4096, 2048, 1024],
        &[2048, 1024, 512],
        &[1024, 512, 256],
        &[256, 128, 64],
        &[128, 64],
        &[32],
    ];
    let residual: &[&[usize]] = &[
        &[3072, 3072, 3072],
        &[2048, 2048, 2048],
        &[1024, 1024, 1024],
        &[512, 512, 512],
        &[128, 128, 128],
        &[32, 32],
    ];
    let candidates = if architecture.family == Family::Residual {
        residual
    } else {
        dense
    };
    let mut smallest_fit = None;
    for layers in candidates {
        let candidate = Architecture {
            family: architecture.family,
            activation: architecture.activation,
            layers: layers.to_vec(),
        };
        let Ok(shape) = candidate.estimate_for(estimate.inputs, estimate.outputs, estimate.rows)
        else {
            continue;
        };
        let Ok(admission) = budget.evaluate(&shape, config, device, Some(probe)) else {
            continue;
        };
        if !admission.fits() {
            continue;
        }
        // These are work targets, not runtime predictions. CPU gets a smaller
        // default, while the GPU target grows with its reported memory budget.
        let target = if admission.uses_gpu {
            let gib = admission.gpu["budgetBytes"]
                .as_u64()
                .or_else(|| admission.gpu["freeBytes"].as_u64())
                .unwrap_or(1 << 30)
                >> 30;
            200_000_000u64.saturating_mul(gib.clamp(1, 16))
        } else {
            30_000_000
        };
        if admission.work <= target {
            return Some(candidate);
        }
        smallest_fit = Some(candidate);
    }
    smallest_fit
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> Config {
        Config {
            epochs: 2,
            batch: 32,
            rate: 0.01,
            optimizer: "adam".into(),
            accumulation: 1,
            checkpoint: 0,
        }
    }

    fn architecture() -> Architecture {
        Architecture {
            family: Family::Dense,
            activation: Activation::Relu,
            layers: vec![256, 128],
        }
    }

    fn budget(available_ram: u64) -> Budget {
        Budget {
            project_storage: MIB,
            project_data: 0,
            project_ram: MIB,
            data_bytes: 4096,
            available_ram: Some(available_ram),
        }
    }

    fn adapter(bytes: u64) -> Value {
        json!({"available":true,"adapter":"test adapter","freeBytes":bytes,"budgetBytes":bytes})
    }

    #[test]
    fn admission_rejects_resource_shortages_before_allocation() -> Result<()> {
        let shape = architecture().estimate_for(512, 4, 100)?;
        let cfg = config();
        let no_gpu = json!({"available":false});
        let ram = budget(0).evaluate(&shape, &cfg, &json!("cpu"), Some(&no_gpu))?;
        assert_eq!(ram.admit().unwrap_err().to_string(), "memory");
        let mut disk = budget(32 << 30);
        disk.project_storage = FILE_LIMIT;
        let disk = disk.evaluate(&shape, &cfg, &json!("cpu"), Some(&no_gpu))?;
        assert_eq!(disk.admit().unwrap_err().to_string(), "size");
        let gpu = budget(32 << 30).evaluate(&shape, &cfg, &json!("gpu"), Some(&adapter(1)))?;
        assert_eq!(gpu.admit().unwrap_err().to_string(), "gpu_memory");
        let auto = budget(32 << 30).evaluate(&shape, &cfg, &json!("auto"), Some(&adapter(1)))?;
        assert!(auto.admit().is_ok());
        assert!(!auto.uses_gpu);
        Ok(())
    }

    #[test]
    fn resource_recommendation_scales_with_the_adapter_budget() -> Result<()> {
        let model = architecture();
        let shape = model.estimate_for(512, 4, 100)?;
        let cfg = config();
        let memory = budget(32 << 30);
        let low = suggested(
            &memory,
            &model,
            &shape,
            &cfg,
            &json!("gpu"),
            &adapter(64 * MIB as u64),
        )
        .context("small adapter suggestion")?;
        let high = suggested(
            &memory,
            &model,
            &shape,
            &cfg,
            &json!("gpu"),
            &adapter(16 << 30),
        )
        .context("large adapter suggestion")?;
        let params = |spec: &Architecture| {
            spec.estimate_for(shape.inputs, shape.outputs, shape.rows)
                .unwrap()
                .params
        };
        assert!(params(&high) > params(&low), "low={low:?}, high={high:?}");
        Ok(())
    }
}
