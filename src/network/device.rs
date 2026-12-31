// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

use anyhow::{Result, bail};
use serde_json::{Value, json};

/// A job owns its compute context. Never serialize a machine-specific device
/// in a project or reuse an immediate context on a different worker thread.
#[derive(Default)]
pub(crate) struct Trainer {
    #[cfg(windows)]
    pub(super) gpu: Option<super::gpu::Gpu>,
}

const AUTO_MIN_ROWS: usize = 1024;

impl Trainer {
    #[cfg(test)]
    pub(crate) fn select(choice: &Value, rows: usize) -> Result<Self> {
        Self::select_for(choice, rows, super::BINS * super::HIDDEN)
    }

    pub(crate) fn select_for(choice: &Value, rows: usize, params: usize) -> Result<Self> {
        let minimum_work = AUTO_MIN_ROWS * super::BINS * super::HIDDEN;
        let work = rows.saturating_mul(params);
        if choice.is_null() || choice == "cpu" || (choice == "auto" && work < minimum_work) {
            return Ok(Self::default());
        }
        let auto = choice == "auto";
        if !auto && choice != "gpu" {
            bail!("device")
        }
        #[cfg(windows)]
        match super::gpu::Gpu::open() {
            Ok(gpu) => return Ok(Self { gpu: Some(gpu) }),
            Err(error) if !auto => return Err(error),
            Err(_) => {}
        }
        if !auto {
            bail!("gpu_unavailable")
        }
        Ok(Self::default())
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
    }
}
