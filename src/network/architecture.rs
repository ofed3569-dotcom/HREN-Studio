// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

#[cfg(test)]
use super::HIDDEN;
use super::{BINS, MAX_LABELS, encoding::MAX_INPUTS};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};

pub const MAX_WIDTH: usize = 32768;
pub const MAX_LAYERS: usize = 32;
pub const MAX_PARAMS: usize = 32 * 1024 * 1024;
pub(super) const LEGACY_PARAMS: usize = 2 * BINS * 256 + 256 + MAX_LABELS * 257;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Family {
    Dense,
    Residual,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Activation {
    Tanh,
    Relu,
    LeakyRelu,
}

impl Activation {
    pub(super) fn apply(self, z: f32) -> f32 {
        match self {
            Self::Tanh => z.tanh(),
            Self::Relu => z.max(0.0),
            Self::LeakyRelu => {
                if z > 0.0 {
                    z
                } else {
                    0.01 * z
                }
            }
        }
    }

    pub(super) fn derivative(self, activated: f32) -> f32 {
        match self {
            Self::Tanh => 1.0 - activated * activated,
            Self::Relu => {
                if activated > 0.0 {
                    1.0
                } else {
                    0.0
                }
            }
            Self::LeakyRelu => {
                if activated > 0.0 {
                    1.0
                } else {
                    0.01
                }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Architecture {
    pub family: Family,
    pub activation: Activation,
    #[serde(deserialize_with = "deserialize_layers")]
    pub layers: Vec<usize>,
}

fn deserialize_layers<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<usize>, D::Error> {
    super::packed::bounded_vec::<D, usize, MAX_LAYERS>(deserializer)
}

impl Architecture {
    pub fn estimate_for(
        &self,
        inputs: usize,
        outputs: usize,
        rows: usize,
    ) -> Result<ModelEstimate> {
        Ok(Layout::build(inputs, outputs, self)?.estimate(rows))
    }

    pub(super) fn dense_tanh(width: usize) -> Self {
        Self {
            family: Family::Dense,
            activation: Activation::Tanh,
            layers: vec![width],
        }
    }

    pub(super) fn legacy_width(&self) -> Option<usize> {
        if self.family == Family::Dense
            && self.activation == Activation::Tanh
            && self.layers.len() == 1
            && matches!(self.layers[0], 32 | 64 | 128 | 256)
        {
            Some(self.layers[0])
        } else {
            None
        }
    }

    pub fn validate(&self) -> Result<()> {
        ensure!(
            (1..=MAX_LAYERS).contains(&self.layers.len()),
            "Architecture must have 1 to {MAX_LAYERS} hidden layers"
        );
        ensure!(
            self.layers
                .iter()
                .all(|width| (1..=MAX_WIDTH).contains(width)),
            "Hidden layer width must be 1 to {MAX_WIDTH}"
        );
        if self.family == Family::Residual {
            ensure!(
                self.layers.len() >= 2 && self.layers.windows(2).all(|pair| pair[0] == pair[1]),
                "Residual architecture requires at least two equal-width hidden layers"
            );
        }
        Ok(())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelEstimate {
    pub inputs: usize,
    pub outputs: usize,
    pub rows: usize,
    pub params: usize,
    pub layer_sizes: Vec<usize>,
    pub activation_units: usize,
    pub storage_bound: usize,
}

/// Bound the serialized bytes of the three parameter and optimizer arrays.
/// Small legacy arrays use JSON numbers and larger arrays use f32le base64.
pub fn parameter_storage_bound(params: usize) -> usize {
    let bytes = if params <= LEGACY_PARAMS { 64 } else { 16 };
    params.saturating_mul(bytes).saturating_add(4096)
}

#[derive(Clone, Copy, Debug)]
pub(super) struct LayerLayout {
    pub(super) input: usize,
    pub(super) output: usize,
    pub(super) weights: usize,
    pub(super) bias: usize,
    pub(super) input_major: bool,
    pub(super) activation: Option<Activation>,
    pub(super) residual: bool,
}

#[derive(Clone, Debug)]
pub(super) struct Layout {
    pub(super) layers: Vec<LayerLayout>,
    pub(super) params: usize,
    // The original one-hidden-layer finite-difference tests use these names.
    #[cfg(test)]
    pub(super) hidden_bias: usize,
    #[cfg(test)]
    pub(super) output_weights: usize,
    #[cfg(test)]
    pub(super) output_bias: usize,
}

impl Layout {
    #[cfg(test)]
    pub(super) fn new(input: usize, classes: usize) -> Self {
        Self::build(input, classes, &Architecture::dense_tanh(HIDDEN)).unwrap()
    }

    pub(super) fn build(
        inputs: usize,
        outputs: usize,
        architecture: &Architecture,
    ) -> Result<Self> {
        architecture.validate()?;
        ensure!(
            (1..=MAX_INPUTS).contains(&inputs) && (1..=MAX_LABELS).contains(&outputs),
            "Invalid input or output dimension"
        );
        let mut layers = Vec::new();
        layers
            .try_reserve_exact(architecture.layers.len() + 1)
            .context("memory")?;
        let mut input = inputs;
        let mut offset = 0usize;
        for (index, output) in architecture
            .layers
            .iter()
            .copied()
            .chain(std::iter::once(outputs))
            .enumerate()
        {
            let hidden = index < architecture.layers.len();
            let weights = input
                .checked_mul(output)
                .context("Model parameter count overflow")?;
            let bias = offset
                .checked_add(weights)
                .context("Model parameter count overflow")?;
            let end = bias
                .checked_add(output)
                .context("Model parameter count overflow")?;
            ensure!(end <= MAX_PARAMS, "Model exceeds {MAX_PARAMS} parameters");
            layers.push(LayerLayout {
                input,
                output,
                weights: offset,
                bias,
                input_major: index == 0,
                activation: hidden.then_some(architecture.activation),
                residual: hidden && index > 0 && architecture.family == Family::Residual,
            });
            input = output;
            offset = end;
        }
        Ok(Self {
            #[cfg(test)]
            hidden_bias: layers[0].bias,
            #[cfg(test)]
            output_weights: layers.last().unwrap().weights,
            #[cfg(test)]
            output_bias: layers.last().unwrap().bias,
            layers,
            params: offset,
        })
    }

    pub(super) fn estimate(&self, rows: usize) -> ModelEstimate {
        let inputs = self.layers[0].input;
        let outputs = self.layers.last().unwrap().output;
        let layer_sizes = std::iter::once(inputs)
            .chain(self.layers.iter().map(|layer| layer.output))
            .collect();
        let activation_units = self.layers[..self.layers.len() - 1]
            .iter()
            .map(|layer| layer.output)
            .sum();
        ModelEstimate {
            inputs,
            outputs,
            rows,
            params: self.params,
            layer_sizes,
            activation_units,
            storage_bound: parameter_storage_bound(self.params),
        }
    }
}
