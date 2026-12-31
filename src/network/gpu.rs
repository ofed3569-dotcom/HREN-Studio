// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Hardware-only DirectCompute 5.0. Buffers belong to the job's device and
//! grow only for the shapes it actually executes. A pass owns its host-side
//! parameters and activations, so joint training can retain multiple passes.

use super::device::{Allocation, DESCRIPTOR_BYTES, MAX_GPU_ROWS, plan_rows};
use super::{Activation, Forward, Layout, MAX_LABELS, MAX_PARAMS, Network};
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{cell::RefCell, ops::Range, sync::OnceLock};
use windows::{
    Win32::Graphics::{
        Direct3D::{
            D3D_DRIVER_TYPE_UNKNOWN, D3D_FEATURE_LEVEL_11_0,
            Fxc::{D3DCOMPILE_IEEE_STRICTNESS, D3DCompile},
        },
        Direct3D11::*,
        Dxgi::*,
    },
    core::{Interface, PCSTR, s},
};

const THREADS: usize = 128;
const MAX_DISPATCH_GROUPS: usize = 65_535;
const MAX_DISPATCH_WORK: usize = 8 * 1024 * 1024;
const INPUT_MAJOR: u32 = 1;
const RESIDUAL: u32 = 2;

#[derive(Clone, Debug)]
struct Layer {
    input: usize,
    output: usize,
    weights: usize,
    bias: usize,
    input_offset: usize,
    output_offset: usize,
    activated_offset: usize,
    adjoint_offset: usize,
    delta_offset: usize,
    previous_adjoint_offset: usize,
    flags: u32,
    nonlinear: bool,
}

impl Layer {
    fn descriptor(&self, rows: usize, start: usize, count: usize) -> Result<[u32; 16]> {
        let fields = [
            rows,
            self.input,
            self.output,
            self.weights,
            self.bias,
            self.input_offset,
            self.output_offset,
            self.activated_offset,
            self.adjoint_offset,
            self.delta_offset,
            self.previous_adjoint_offset,
            self.flags as usize,
            start,
            count,
            0,
            0,
        ];
        let mut words = [0u32; 16];
        for (word, field) in words.iter_mut().zip(fields) {
            *word = u32::try_from(field).context("gpu_size")?;
        }
        Ok(words)
    }
}

#[derive(Debug)]
struct Shape {
    rows: usize,
    input_words: usize,
    layers: Vec<Layer>,
    allocation: Allocation,
}

fn product(a: usize, b: usize) -> Result<usize> {
    a.checked_mul(b).context("gpu_size")
}

fn add(a: usize, b: usize) -> Result<usize> {
    a.checked_add(b).context("gpu_size")
}

impl Shape {
    fn new(layout: &Layout, rows: usize) -> Result<Self> {
        ensure!(
            (1..=MAX_GPU_ROWS).contains(&rows)
                && (1..=MAX_PARAMS).contains(&layout.params)
                && !layout.layers.is_empty(),
            "gpu_size"
        );
        let input = layout.layers[0].input;
        let output = layout.layers.last().unwrap().output;
        ensure!(input > 0 && (1..=MAX_LABELS).contains(&output), "gpu_size");
        let input_words = product(rows, input)?;
        let mut activation_words = input_words;
        let mut delta_words = 0;
        let mut parameter = 0;
        let mut previous_width = input;
        let mut previous_activation = 0;
        let mut previous_adjoint = 0;
        let mut layers = Vec::with_capacity(layout.layers.len());
        for (index, layer) in layout.layers.iter().enumerate() {
            let last = index + 1 == layout.layers.len();
            let weight_count = product(layer.input, layer.output)?;
            ensure!(
                layer.input == previous_width
                    && layer.output > 0
                    && layer.weights == parameter
                    && layer.bias == add(parameter, weight_count)?
                    && layer.activation.is_none() == last
                    && layer.input_major == (index == 0)
                    && (!layer.residual || (!last && index > 0 && layer.input == layer.output)),
                "gpu_size"
            );
            parameter = add(layer.bias, layer.output)?;
            let layer_words = product(rows, layer.output)?;
            let output_offset = activation_words;
            activation_words = add(activation_words, layer_words)?;
            let activated_offset = if layer.residual {
                let offset = activation_words;
                activation_words = add(activation_words, layer_words)?;
                offset
            } else {
                output_offset
            };
            let adjoint_offset = delta_words;
            delta_words = add(delta_words, layer_words)?;
            let delta_offset = if layer.residual {
                let offset = delta_words;
                delta_words = add(delta_words, layer_words)?;
                offset
            } else {
                adjoint_offset
            };
            let activation = match layer.activation {
                None => 0,
                Some(Activation::Tanh) => 1,
                Some(Activation::Relu) => 2,
                Some(Activation::LeakyRelu) => 3,
            };
            let flags = (activation << 2)
                | if layer.input_major { INPUT_MAJOR } else { 0 }
                | if layer.residual { RESIDUAL } else { 0 };
            layers.push(Layer {
                input: layer.input,
                output: layer.output,
                weights: layer.weights,
                bias: layer.bias,
                input_offset: previous_activation,
                output_offset,
                activated_offset,
                adjoint_offset,
                delta_offset,
                previous_adjoint_offset: previous_adjoint,
                flags,
                nonlinear: layer.activation.is_some(),
            });
            previous_width = layer.output;
            previous_activation = output_offset;
            previous_adjoint = adjoint_offset;
        }
        ensure!(parameter == layout.params, "gpu_size");
        let allocation = Allocation::new(
            layout.params,
            activation_words / rows,
            delta_words / rows,
            rows,
        )?;
        Ok(Self {
            rows,
            input_words,
            layers,
            allocation,
        })
    }

    fn final_layer(&self) -> &Layer {
        self.layers.last().unwrap()
    }
}

pub(super) struct Pass {
    weights: Vec<f32>,
    activations: Vec<f32>,
    shape: Shape,
    pub(super) output: Vec<Forward>,
}

struct Storage {
    buffer: ID3D11Buffer,
    view: ID3D11UnorderedAccessView,
}

struct Buffers {
    weights: Storage,
    activations: Storage,
    deltas: Storage,
    gradients: Storage,
    readback: ID3D11Buffer,
    descriptor: ID3D11Buffer,
    allocation: Allocation,
}

fn allocate(device: &ID3D11Device, desc: D3D11_BUFFER_DESC) -> Result<ID3D11Buffer> {
    let mut buffer = None;
    // SAFETY: descriptors have checked, nonzero sizes and no initial data.
    unsafe { device.CreateBuffer(&desc, None, Some(&mut buffer)) }.context("gpu_memory")?;
    buffer.context("gpu_memory")
}

impl Storage {
    fn new(device: &ID3D11Device, words: usize) -> Result<Self> {
        let bytes = u32::try_from(product(words, 4)?).context("gpu_size")?;
        let buffer = allocate(
            device,
            D3D11_BUFFER_DESC {
                ByteWidth: bytes,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_UNORDERED_ACCESS.0 as u32,
                MiscFlags: D3D11_RESOURCE_MISC_BUFFER_STRUCTURED.0 as u32,
                StructureByteStride: 4,
                ..Default::default()
            },
        )?;
        let mut view = None;
        // SAFETY: the structured buffer has a stride of one float and supports UAVs.
        unsafe { device.CreateUnorderedAccessView(&buffer, None, Some(&mut view)) }
            .context("gpu_memory")?;
        Ok(Self {
            buffer,
            view: view.context("gpu_memory")?,
        })
    }
}

impl Buffers {
    fn new(device: &ID3D11Device, allocation: Allocation) -> Result<Self> {
        let weights = Storage::new(device, allocation.params)?;
        let activations = Storage::new(device, allocation.activations)?;
        let deltas = Storage::new(device, allocation.deltas)?;
        let gradients = Storage::new(device, allocation.params)?;
        let readback = allocate(
            device,
            D3D11_BUFFER_DESC {
                ByteWidth: u32::try_from(product(allocation.staging, 4)?).context("gpu_size")?,
                Usage: D3D11_USAGE_STAGING,
                CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                ..Default::default()
            },
        )?;
        let descriptor = allocate(
            device,
            D3D11_BUFFER_DESC {
                ByteWidth: DESCRIPTOR_BYTES as u32,
                Usage: D3D11_USAGE_DEFAULT,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            },
        )?;
        Ok(Self {
            weights,
            activations,
            deltas,
            gradients,
            readback,
            descriptor,
            allocation,
        })
    }
}

pub(super) struct Gpu {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    adapter: Option<IDXGIAdapter3>,
    name: String,
    fallback_budget: u64,
    buffers: RefCell<Option<Buffers>>,
    shaders: [ID3D11ComputeShader; 4],
}

fn compile(entry: PCSTR) -> Result<Vec<u8>> {
    let source = include_bytes!("training.hlsl");
    let (mut object, mut errors) = (None, None);
    // SAFETY: immutable compiled-in HLSL, no include callback or external source.
    let result = unsafe {
        D3DCompile(
            source.as_ptr().cast(),
            source.len(),
            PCSTR::null(),
            None,
            None,
            entry,
            s!("cs_5_0"),
            D3DCOMPILE_IEEE_STRICTNESS,
            0,
            &mut object,
            Some(&mut errors),
        )
    };
    if let Err(e) = result {
        if let Some(errors) = errors {
            // SAFETY: the blob owns the bytes throughout the diagnostic copy.
            let bytes = unsafe {
                std::slice::from_raw_parts(
                    errors.GetBufferPointer().cast::<u8>(),
                    errors.GetBufferSize(),
                )
            };
            anyhow::bail!("{}: {}", e, String::from_utf8_lossy(bytes))
        }
        return Err(e.into());
    }
    let code = object.context("Empty shader")?;
    // SAFETY: bytes are copied before releasing the compiled blob.
    Ok(unsafe {
        std::slice::from_raw_parts(code.GetBufferPointer().cast::<u8>(), code.GetBufferSize())
    }
    .to_vec())
}

fn bytecode() -> Result<&'static [Vec<u8>; 4]> {
    static CACHE: OnceLock<[Vec<u8>; 4]> = OnceLock::new();
    if let Some(s) = CACHE.get() {
        return Ok(s);
    }
    let compiled = [
        compile(s!("project"))?,
        compile(s!("activation_delta"))?,
        compile(s!("propagate"))?,
        compile(s!("reduce_gradients"))?,
    ];
    Ok(CACHE.get_or_init(|| compiled))
}

struct Candidate {
    adapter: IDXGIAdapter1,
    name: String,
    fallback_budget: u64,
    rank: u64,
}

fn memory(adapter: &IDXGIAdapter3) -> Option<DXGI_QUERY_VIDEO_MEMORY_INFO> {
    let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
    // SAFETY: node zero and a valid output struct. Usage applies to this process.
    unsafe { adapter.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info) }.ok()?;
    Some(info)
}

fn free_memory(adapter: &IDXGIAdapter3) -> Option<u64> {
    memory(adapter)
        .filter(|m| m.Budget > 0)
        .map(|m| m.Budget.saturating_sub(m.CurrentUsage))
}

fn fallback_budget(dedicated: u64, shared: u64) -> u64 {
    // Some old drivers do not expose IDXGIAdapter3. Dedicated memory is a
    // capacity, not free memory; use a conservative allowance. Integrated
    // adapters with little dedicated memory may use a portion of shared RAM.
    let own = dedicated.saturating_sub(dedicated / 4);
    if dedicated >= 256 * 1024 * 1024 {
        own
    } else {
        own.max(shared / 4)
    }
}

fn adapters() -> Result<Vec<Candidate>> {
    // SAFETY: DXGI returns owned COM references and fixed-size adapter descriptions.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        let mut list = Vec::new();
        for index in 0..u32::MAX {
            let Ok(a) = factory.EnumAdapters1(index) else {
                break;
            };
            let Ok(d) = a.GetDesc1() else {
                continue;
            };
            if d.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 | DXGI_ADAPTER_FLAG_REMOTE.0 as u32)
                != 0
            {
                continue;
            }
            let end = d
                .Description
                .iter()
                .position(|&x| x == 0)
                .unwrap_or(d.Description.len());
            let fallback =
                fallback_budget(d.DedicatedVideoMemory as u64, d.SharedSystemMemory as u64);
            let rank = a
                .cast::<IDXGIAdapter3>()
                .ok()
                .as_ref()
                .and_then(free_memory)
                .unwrap_or(fallback);
            list.push(Candidate {
                adapter: a,
                name: String::from_utf16_lossy(&d.Description[..end]),
                fallback_budget: fallback,
                rank,
            });
        }
        list.sort_by_key(|item| std::cmp::Reverse(item.rank));
        Ok(list)
    }
}

fn memory_error(error: &anyhow::Error) -> bool {
    error.to_string() == "gpu_memory"
        || error
            .downcast_ref::<windows::core::Error>()
            .is_some_and(|e| e.code().0 as u32 == 0x8007000e)
}

fn zeroed(words: usize) -> Result<Vec<f32>> {
    let mut values = Vec::new();
    values.try_reserve_exact(words).context("gpu_memory")?;
    values.resize(words, 0.0);
    Ok(values)
}

fn region(first: usize, last: usize) -> D3D11_BOX {
    // All resources are bounded by Allocation to at most 128 MiB.
    D3D11_BOX {
        left: (first * 4) as u32,
        right: (last * 4) as u32,
        bottom: 1,
        back: 1,
        ..Default::default()
    }
}

impl Gpu {
    pub(crate) fn open() -> Result<Self> {
        let mut exhausted = false;
        for candidate in adapters().context("gpu_unavailable")? {
            match Self::create(candidate) {
                Ok(gpu) => return Ok(gpu),
                Err(error) => exhausted |= memory_error(&error),
            }
        }
        anyhow::bail!(if exhausted {
            "gpu_memory"
        } else {
            "gpu_unavailable"
        })
    }

    pub(super) fn open_for_model(model: &Network, batch: usize) -> Result<Self> {
        let layout = model.layout()?;
        Shape::new(&layout, 1)?;
        let mut exhausted = false;
        for candidate in adapters().context("gpu_unavailable")? {
            let result = (|| {
                let gpu = Self::create(candidate)?;
                let rows = gpu.max_rows(model)?.min(batch.max(1));
                gpu.ensure_buffers(Shape::new(&layout, rows)?.allocation)?;
                Ok::<_, anyhow::Error>(gpu)
            })();
            match result {
                Ok(gpu) => return Ok(gpu),
                Err(error) => {
                    exhausted |= memory_error(&error);
                    #[cfg(test)]
                    eprintln!("DirectCompute: {error:#}");
                }
            }
        }
        anyhow::bail!(if exhausted {
            "gpu_memory"
        } else {
            "gpu_unavailable"
        })
    }

    pub(super) fn estimate(
        params: usize,
        activation_units: usize,
        delta_units: usize,
        requested: usize,
    ) -> Option<Value> {
        let minimum = Allocation::new(params, activation_units, delta_units, 1)
            .map(|a| a.required_bytes())
            .unwrap_or(0);
        let mut unavailable = None;
        for candidate in adapters().ok()? {
            let Ok(gpu) = Self::create(candidate) else {
                continue;
            };
            let free = gpu.free_bytes();
            let available = free.unwrap_or(gpu.fallback_budget);
            match plan_rows(params, activation_units, delta_units, requested, |a| {
                a.required_bytes() <= available
            }) {
                Ok((rows, allocation)) => {
                    return Some(
                        json!({"available":true,"adapter":gpu.name(),"freeBytes":free,
                    "budgetBytes":available,"requiredBytes":allocation.required_bytes(),"batchRows":rows,"fits":true}),
                    );
                }
                Err(_) => {
                    if unavailable.is_none() {
                        unavailable = Some(
                            json!({"available":true,"adapter":gpu.name(),"freeBytes":free,
                        "budgetBytes":available,"requiredBytes":minimum,"batchRows":0,"fits":false}),
                        );
                    }
                }
            }
        }
        unavailable
    }

    fn create(candidate: Candidate) -> Result<Self> {
        let adapter = candidate.adapter.cast::<IDXGIAdapter3>().ok();
        let (mut device, mut context) = (None, None);
        // SAFETY: explicitly enumerated physical adapter. No WARP or reference fallback.
        unsafe {
            D3D11CreateDevice(
                &candidate.adapter,
                D3D_DRIVER_TYPE_UNKNOWN,
                Default::default(),
                D3D11_CREATE_DEVICE_FLAG(0),
                Some(&[D3D_FEATURE_LEVEL_11_0]),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )?
        };
        let device = device.context("gpu_unavailable")?;
        let context = context.context("gpu_unavailable")?;
        let code = bytecode()?;
        let shader = |bytes: &[u8]| -> Result<ID3D11ComputeShader> {
            let mut out = None;
            // SAFETY: compiled shader bytes are owned by the cache.
            unsafe { device.CreateComputeShader(bytes, None, Some(&mut out))? }
            out.context("gpu_unavailable")
        };
        let shaders = [
            shader(&code[0])?,
            shader(&code[1])?,
            shader(&code[2])?,
            shader(&code[3])?,
        ];
        Ok(Self {
            device,
            context,
            adapter,
            name: candidate.name,
            fallback_budget: candidate.fallback_budget,
            buffers: RefCell::new(None),
            shaders,
        })
    }

    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(super) fn usage(&self) -> Option<u64> {
        self.adapter
            .as_ref()
            .and_then(memory)
            .map(|m| m.CurrentUsage)
    }

    fn free_bytes(&self) -> Option<u64> {
        self.adapter.as_ref().and_then(free_memory)
    }

    pub(super) fn bytes(&self) -> u64 {
        self.buffers
            .borrow()
            .as_ref()
            .map_or(0, |buffers| buffers.allocation.bytes())
    }

    pub(super) fn max_rows(&self, model: &Network) -> Result<usize> {
        let shape = Shape::new(&model.layout()?, 1)?;
        let current = self
            .buffers
            .borrow()
            .as_ref()
            .map(|buffers| buffers.allocation);
        let available = self
            .free_bytes()
            .map(|free| free.saturating_add(current.map_or(0, Allocation::local_bytes)))
            .unwrap_or(self.fallback_budget);
        let (rows, _) = plan_rows(
            shape.allocation.params,
            shape.allocation.activations,
            shape.allocation.deltas,
            MAX_GPU_ROWS,
            |a| {
                current.is_some_and(|capacity| capacity.contains(a))
                    || a.required_bytes() <= available
            },
        )?;
        Ok(rows)
    }

    fn ensure_buffers(&self, allocation: Allocation) -> Result<()> {
        let mut slot = self.buffers.borrow_mut();
        if slot
            .as_ref()
            .is_some_and(|b| b.allocation.contains(allocation))
        {
            return Ok(());
        }
        // All previous dispatches using the old buffers finished at readback.
        *slot = None;
        // SAFETY: context belongs to this job and no borrowed buffer survives here.
        unsafe {
            self.context.ClearState();
            self.context.Flush();
        }
        let available = self.free_bytes().unwrap_or(self.fallback_budget);
        ensure!(allocation.required_bytes() <= available, "gpu_memory");
        *slot = Some(Buffers::new(&self.device, allocation)?);
        Ok(())
    }

    fn upload(&self, buffer: &ID3D11Buffer, offset: usize, values: &[f32]) {
        // SAFETY: callers derive offsets and lengths from the checked shape.
        unsafe {
            self.context.UpdateSubresource(
                buffer,
                0,
                Some(&region(offset, offset + values.len())),
                values.as_ptr().cast(),
                0,
                0,
            );
        }
    }

    fn read(
        &self,
        buffers: &Buffers,
        source: &ID3D11Buffer,
        range: Range<usize>,
        output: &mut [f32],
    ) -> Result<()> {
        ensure!(
            !output.is_empty()
                && range.len() == output.len()
                && output.len() <= buffers.allocation.staging,
            "gpu_size"
        );
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        // SAFETY: source range is from the checked shape, destination staging
        // holds the requested words, and map is paired with unmap before return.
        unsafe {
            self.context.CopySubresourceRegion(
                &buffers.readback,
                0,
                0,
                0,
                0,
                source,
                0,
                Some(&region(range.start, range.end)),
            );
            self.context
                .Map(&buffers.readback, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .context("gpu_failed")?;
            if !mapped.pData.is_null() {
                std::ptr::copy_nonoverlapping(
                    mapped.pData.cast::<f32>(),
                    output.as_mut_ptr(),
                    output.len(),
                );
            }
            self.context.Unmap(&buffers.readback, 0);
            ensure!(!mapped.pData.is_null(), "gpu_failed");
            self.device.GetDeviceRemovedReason().context("gpu_failed")?;
        }
        ensure!(output.iter().all(|v| v.is_finite()), "gpu_failed");
        Ok(())
    }

    fn with_bound(&self, buffers: &Buffers, action: impl FnOnce() -> Result<()>) -> Result<()> {
        let views = [
            Some(buffers.weights.view.clone()),
            Some(buffers.activations.view.clone()),
            Some(buffers.deltas.view.clone()),
            Some(buffers.gradients.view.clone()),
        ];
        // SAFETY: each UAV references a distinct resource and the constant
        // descriptor is exactly 64 bytes. All commands use this context only.
        unsafe {
            self.context
                .CSSetUnorderedAccessViews(0, 4, Some(views.as_ptr()), None);
            self.context
                .CSSetConstantBuffers(0, Some(&[Some(buffers.descriptor.clone())]));
        }
        let result = action();
        // SAFETY: detach UAVs before any upload, copy, readback or reallocation.
        unsafe {
            self.context.CSSetUnorderedAccessViews(
                0,
                4,
                Some([None, None, None, None].as_ptr()),
                None,
            );
            self.context.CSSetConstantBuffers(0, Some(&[None]));
        }
        result?;
        // SAFETY: queries only the state of this device.
        unsafe { self.device.GetDeviceRemovedReason() }.context("gpu_failed")?;
        Ok(())
    }

    fn dispatch(
        &self,
        buffers: &Buffers,
        shader: usize,
        layer: &Layer,
        rows: usize,
        items: usize,
        work_per_item: usize,
    ) -> Result<()> {
        ensure!(items > 0 && work_per_item > 0, "gpu_size");
        let tile =
            (MAX_DISPATCH_WORK / work_per_item).clamp(THREADS, MAX_DISPATCH_GROUPS * THREADS);
        // SAFETY: compiled shader and the descriptor buffer are bound on the
        // private immediate context. Each tile has a checked thread range;
        // the final partial group is guarded in HLSL.
        unsafe {
            self.context.CSSetShader(&self.shaders[shader], None);
            let mut start = 0;
            while start < items {
                let count = (items - start).min(tile);
                let descriptor = layer.descriptor(rows, start, count)?;
                self.context.UpdateSubresource(
                    &buffers.descriptor,
                    0,
                    None,
                    descriptor.as_ptr().cast(),
                    0,
                    0,
                );
                self.context.Dispatch(count.div_ceil(THREADS) as u32, 1, 1);
                start += count;
            }
        }
        Ok(())
    }

    pub(super) fn forward(&self, model: &Network, rows: &[&[(usize, f32)]]) -> Result<Pass> {
        ensure!(
            !rows.is_empty() && rows.len() <= self.max_rows(model)?,
            "gpu_memory"
        );
        let shape = Shape::new(&model.layout()?, rows.len())?;
        ensure!(
            model.weights.len() == shape.allocation.params
                && model.weights.iter().all(|v| v.is_finite()),
            "gpu_failed"
        );
        self.ensure_buffers(shape.allocation)?;
        let mut weights = Vec::new();
        weights
            .try_reserve_exact(model.weights.len())
            .context("gpu_memory")?;
        weights.extend_from_slice(&model.weights);
        let mut activations = zeroed(shape.allocation.activations)?;
        let inputs = shape.layers[0].input;
        for (row, &sample) in rows.iter().enumerate() {
            ensure!(
                sample.windows(2).all(|pair| pair[0].0 < pair[1].0),
                "gpu_failed"
            );
            for &(index, value) in sample {
                ensure!(index < inputs && value.is_finite(), "gpu_failed");
                activations[row * inputs + index] = value;
            }
        }
        let slot = self.buffers.borrow();
        let buffers = slot.as_ref().context("gpu_failed")?;
        self.upload(&buffers.weights.buffer, 0, &weights);
        self.upload(
            &buffers.activations.buffer,
            0,
            &activations[..shape.input_words],
        );
        self.with_bound(buffers, || {
            for layer in &shape.layers {
                self.dispatch(
                    buffers,
                    0,
                    layer,
                    shape.rows,
                    product(shape.rows, layer.output)?,
                    layer.input,
                )?;
            }
            Ok(())
        })?;
        self.read(
            buffers,
            &buffers.activations.buffer,
            shape.input_words..shape.allocation.activations,
            &mut activations[shape.input_words..],
        )?;
        let last = shape.final_layer();
        let mut output = Vec::with_capacity(shape.rows);
        for row in 0..shape.rows {
            let start = last.output_offset + row * last.output;
            let mut scores = [0.0; MAX_LABELS];
            scores[..last.output].copy_from_slice(&activations[start..start + last.output]);
            output.push(model.complete_forward(Vec::new(), scores));
        }
        Ok(Pass {
            weights,
            activations,
            shape,
            output,
        })
    }

    pub(super) fn backward(
        &self,
        pass: Pass,
        deltas: &[[f32; MAX_LABELS]],
        gradient: &mut [f32],
    ) -> Result<()> {
        let shape = pass.shape;
        ensure!(
            gradient.len() == shape.allocation.params && deltas.len() == shape.rows,
            "gpu_failed"
        );
        self.ensure_buffers(shape.allocation)?;
        let last = shape.final_layer();
        let mut output_delta = zeroed(product(shape.rows, last.output)?)?;
        for (target, source) in output_delta.chunks_exact_mut(last.output).zip(deltas) {
            target.copy_from_slice(&source[..last.output]);
        }
        ensure!(output_delta.iter().all(|v| v.is_finite()), "gpu_failed");
        let slot = self.buffers.borrow();
        let buffers = slot.as_ref().context("gpu_failed")?;
        self.upload(&buffers.weights.buffer, 0, &pass.weights);
        self.upload(&buffers.activations.buffer, 0, &pass.activations);
        self.upload(&buffers.deltas.buffer, last.adjoint_offset, &output_delta);
        self.with_bound(buffers, || {
            for (index, layer) in shape.layers.iter().enumerate().rev() {
                if layer.nonlinear {
                    self.dispatch(
                        buffers,
                        1,
                        layer,
                        shape.rows,
                        product(shape.rows, layer.output)?,
                        1,
                    )?;
                }
                self.dispatch(
                    buffers,
                    3,
                    layer,
                    shape.rows,
                    add(product(layer.input, layer.output)?, layer.output)?,
                    shape.rows,
                )?;
                if index > 0 {
                    self.dispatch(
                        buffers,
                        2,
                        layer,
                        shape.rows,
                        product(shape.rows, layer.input)?,
                        layer.output,
                    )?;
                }
            }
            Ok(())
        })?;
        let mut part = zeroed(shape.allocation.params)?;
        self.read(
            buffers,
            &buffers.gradients.buffer,
            0..shape.allocation.params,
            &mut part,
        )?;
        ensure!(
            gradient.iter().zip(&part).all(|(a, b)| (a + b).is_finite()),
            "gpu_failed"
        );
        for (total, value) in gradient.iter_mut().zip(part) {
            *total += value;
        }
        Ok(())
    }
}

impl Drop for Gpu {
    fn drop(&mut self) {
        // SAFETY: remove outstanding shader references before releasing the device.
        unsafe {
            self.context.ClearState();
            self.context.Flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{
        Architecture, Config, Family, Sample, Trainer, data::Target, features, parse_csv,
        parse_training_csv,
    };
    use super::*;

    #[test]
    fn shaders_compile_and_descriptors_keep_large_integer_offsets() -> Result<()> {
        bytecode()?;
        let layout = Layout::build(
            2,
            2,
            &Architecture {
                family: Family::Dense,
                activation: Activation::Tanh,
                layers: vec![4096, 4096],
            },
        )?;
        let shape = Shape::new(&layout, 1)?;
        let layer = &shape.layers[1];
        assert!(layer.bias > 1 << 24);
        let descriptor = layer.descriptor(1, 16_777_217, 128)?;
        assert_eq!(descriptor[4] as usize, layer.bias);
        assert_eq!(descriptor[12], 16_777_217);
        assert!(Shape::new(&layout, MAX_GPU_ROWS + 1).is_err());
        assert_eq!(fallback_budget(4 << 30, 16 << 30), 3 << 30);
        assert_eq!(fallback_budget(0, 8 << 30), 2 << 30);
        Ok(())
    }

    fn compare_gradients(
        model: &Network,
        gpu: &Gpu,
        rows: &[&[(usize, f32)]],
        score_tolerance: f32,
        gradient_tolerance: f32,
    ) -> Result<()> {
        let layout = model.layout()?;
        let pass = gpu.forward(model, rows)?;
        let mut reference = zeroed(layout.params)?;
        let mut measured = zeroed(layout.params)?;
        let mut deltas = Vec::new();
        for (&input, forward) in rows.iter().zip(&pass.output) {
            let cpu = model.forward(&layout, input)?;
            for (a, b) in cpu.scores.iter().zip(&forward.scores) {
                assert!((a - b).abs() < score_tolerance, "score {a} versus {b}");
            }
            // Same supplied output adjoints isolate the derivative of the
            // multilayer/residual graph from any loss normalization difference.
            let mut delta = [0.0; MAX_LABELS];
            for (i, d) in delta[..model.labels.len()].iter_mut().enumerate() {
                *d = if i % 2 == 0 { 0.17 } else { -0.23 };
            }
            model.accumulate_logits_gradient(&layout, input, &cpu, &delta, &mut reference)?;
            deltas.push(delta);
        }
        gpu.backward(pass, &deltas, &mut measured)?;
        let max = reference
            .iter()
            .zip(&measured)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        println!("{} parameters: max gradient delta {max:e}", layout.params);
        assert!(max < gradient_tolerance, "gradient delta {max:e}");
        Ok(())
    }

    #[test]
    #[ignore = "requires a physical Direct3D 11 GPU"]
    fn hardware_gradients_and_optimizer_agree_with_cpu() -> Result<()> {
        let trainer = Trainer::select(&json!("gpu"), 60)?;
        let gpu = trainer.gpu.as_ref().unwrap();
        println!("Hardware {:?}", gpu.name());
        let data = parse_csv(include_str!("../../assets/helpdesk.csv"))?;
        for kind in ["word", "char", "hybrid"] {
            let original = Network::new(kind, &data, 42)?;
            let layout = original.layout()?;
            let rows = data
                .iter()
                .map(|sample| features(kind, &sample.text))
                .collect::<Vec<_>>();
            let refs = rows.iter().map(Vec::as_slice).collect::<Vec<_>>();
            let pass = gpu.forward(&original, &refs)?;
            let mut reference = zeroed(layout.params)?;
            let mut measured = zeroed(layout.params)?;
            let mut deltas = vec![];
            for ((input, sample), forward) in rows.iter().zip(&data).zip(&pass.output) {
                let target = original.labels.binary_search(&sample.label).unwrap();
                let cpu = original.forward(&layout, input)?;
                for (a, b) in cpu.scores.iter().zip(&forward.scores) {
                    assert!((a - b).abs() < 2e-6, "{a} {b}");
                }
                let (_, cpu_delta) = original.loss_deltas(&Target::Class(target), &cpu);
                original.accumulate_logits_gradient(
                    &layout,
                    input,
                    &cpu,
                    &cpu_delta,
                    &mut reference,
                )?;
                let (_, delta) = original.loss_deltas(&Target::Class(target), forward);
                deltas.push(delta);
            }
            gpu.backward(pass, &deltas, &mut measured)?;
            let max = reference
                .iter()
                .zip(&measured)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f32::max);
            println!("{kind} gradient max abs {max:e}");
            assert!(max < 2e-5);
            for optimizer in ["adam", "sgd"] {
                let cfg = Config {
                    epochs: 3,
                    rate: 0.01,
                    batch: 7,
                    accumulation: 3,
                    optimizer: optimizer.into(),
                    checkpoint: 0,
                };
                let (mut a, mut b) = (original.clone(), original.clone());
                for _ in 0..cfg.epochs {
                    let x = a.train_epoch(&data, &cfg)?;
                    let y = b.train_epoch_with(&data, &cfg, &trainer)?;
                    assert!((x - y).abs() < 2e-5, "{x} {y}");
                    assert_eq!(a.rng_state, b.rng_state);
                    assert_eq!(a.adam_steps, b.adam_steps);
                }
                let diff = a
                    .weights
                    .iter()
                    .zip(&b.weights)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0, f32::max);
                println!("{kind} {optimizer} max weight delta {diff:e}");
                assert!(diff < 0.0005);
                assert_ne!(b.weights, original.weights);
            }
        }
        let data = (0..573)
            .map(|i| Sample {
                text: format!("shipment order {i}"),
                label: format!("{:02}", i % 64),
            })
            .collect::<Vec<_>>();
        let mut a = Network::new("hybrid", &data, 21)?;
        let mut b = a.clone();
        let cfg = Config {
            epochs: 1,
            rate: 0.01,
            batch: 300,
            accumulation: 1,
            optimizer: "sgd".into(),
            checkpoint: 0,
        };
        a.train_epoch(&data, &cfg)?;
        b.train_epoch_with(&data, &cfg, &trainer)?;
        assert!(
            a.weights
                .iter()
                .zip(&b.weights)
                .all(|(a, b)| (a - b).abs() < 1e-5)
        );
        assert!(Trainer::select(&json!("auto"), 1024)?.is_gpu());
        Ok(())
    }

    #[test]
    #[ignore = "requires a physical Direct3D 11 GPU"]
    fn hardware_sized_signal_and_reply_agree_with_cpu() -> Result<()> {
        let regression = (0..259)
            .map(|i| {
                let x = (i % 5) as f32 * 0.4 - 0.8;
                let y = (i % 7) as f32 * 0.25 - 0.75;
                Sample {
                    text: json!({"x":x,"y":y}).to_string(),
                    label: json!({"a":x*0.5,"b":y*0.5}).to_string(),
                }
            })
            .collect::<Vec<_>>();
        let classifier = parse_training_csv(
            "in:x,label\n-1,low\n-0.5,low\n0.3,high\n1,high\n",
            "signal-classifier",
        )?;
        let replies = (0..2)
            .map(|part| Sample {
                text: format!("example {part}"),
                label: (0..40)
                    .map(|i| format!("token{}", part * 40 + i))
                    .collect::<Vec<_>>()
                    .join(" "),
            })
            .collect::<Vec<_>>();
        for (kind, width, data) in [
            ("signal", 256, regression),
            ("signal-classifier", 64, classifier),
            ("reply", 128, replies),
        ] {
            let mut cpu = Network::new_sized(kind, &data, 31, width)?;
            let mut gpu = cpu.clone();
            let cfg = Config {
                epochs: 1,
                rate: 0.01,
                batch: if kind == "signal" { 257 } else { 17 },
                optimizer: "sgd".into(),
                accumulation: 1,
                checkpoint: 0,
            };
            let trainer = Trainer::select_for_model(
                &json!("gpu"),
                &cpu,
                cpu.training_rows(&data)?,
                cfg.batch,
            )?;
            let x = cpu.train_epoch(&data, &cfg)?;
            let y = gpu.train_epoch_with(&data, &cfg, &trainer)?;
            let max = cpu
                .weights
                .iter()
                .zip(&gpu.weights)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f32::max);
            println!(
                "{kind} width {width}: loss delta {:e}, max weight delta {max:e}",
                (x - y).abs()
            );
            assert!((x - y).abs() < 2e-4);
            assert!(max < 1e-4);
            assert_eq!(cpu.rng_state, gpu.rng_state);
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a physical Direct3D 11 GPU"]
    fn hardware_deep_dense_residual_and_all_activations() -> Result<()> {
        let data = parse_training_csv(
            "in:x,in:y,out:a,out:b\n-0.8,-0.5,-0.2,0.3\n0.7,-0.2,0.1,0.2\n0.4,0.9,0.4,-0.4\n-0.1,0.2,0.0,0.1\n",
            "signal",
        )?;
        let gpu = Gpu::open()?;
        let rows = [vec![(0, 0.4), (1, -0.7)], vec![(0, -0.3), (1, 0.2)]];
        let refs = rows.iter().map(Vec::as_slice).collect::<Vec<_>>();
        for activation in [Activation::Tanh, Activation::Relu, Activation::LeakyRelu] {
            for family in [Family::Dense, Family::Residual] {
                let layers = if family == Family::Residual {
                    vec![384, 384, 384]
                } else {
                    vec![512, 83, 320, 31]
                };
                let model = Network::new_architecture(
                    "signal",
                    &data,
                    55,
                    Architecture {
                        family,
                        activation,
                        layers,
                    },
                )?;
                compare_gradients(&model, &gpu, &refs, 2e-5, 1e-4)?;
                let cfg = Config {
                    epochs: 1,
                    rate: 0.01,
                    batch: 3,
                    optimizer: "sgd".into(),
                    accumulation: 1,
                    checkpoint: 0,
                };
                let trainer =
                    Trainer::select_for_model(&json!("gpu"), &model, data.len(), cfg.batch)?;
                let (mut a, mut b) = (model.clone(), model);
                let x = a.train_epoch(&data, &cfg)?;
                let y = b.train_epoch_with(&data, &cfg, &trainer)?;
                assert!(
                    (x - y).abs() < 2e-4,
                    "{family:?} {activation:?}: loss {x} {y}"
                );
                let max = a
                    .weights
                    .iter()
                    .zip(&b.weights)
                    .map(|(a, b)| (a - b).abs())
                    .fold(0.0, f32::max);
                assert!(
                    max < 1e-4,
                    "{family:?} {activation:?}: weight delta {max:e}"
                );
            }
        }
        Ok(())
    }

    #[test]
    #[ignore = "requires a physical Direct3D 11 GPU with room for an eight-million-parameter model"]
    fn hardware_large_dispatch_is_tiled_and_batch_is_adaptive() -> Result<()> {
        let data = parse_training_csv("in:x,in:y,out:a\n-0.8,0.1,-0.2\n0.9,0.4,0.6\n", "signal")?;
        let model = Network::new_architecture(
            "signal",
            &data,
            99,
            Architecture {
                family: Family::Dense,
                activation: Activation::Tanh,
                layers: vec![4096, 2048],
            },
        )?;
        let gpu = Gpu::open_for_model(&model, 1)?;
        let layout = model.layout()?;
        let second = &layout.layers[1];
        assert!(second.input * second.output + second.output > MAX_DISPATCH_GROUPS * THREADS);
        let rows = gpu.max_rows(&model)?;
        assert!((1..MAX_GPU_ROWS).contains(&rows));
        let input = [(0, 0.4), (1, -0.7)];
        let oversized = vec![input.as_slice(); rows + 1];
        assert!(gpu.forward(&model, &oversized).is_err());
        compare_gradients(&model, &gpu, &[input.as_slice()], 8e-5, 1e-4)?;
        drop(gpu);

        // Train the full model, including parameter updates, after the direct
        // gradient check. The CPU and GPU epochs are measured sequentially.
        let config = Config {
            epochs: 1,
            rate: 0.01,
            batch: 2,
            optimizer: "sgd".into(),
            accumulation: 1,
            checkpoint: 0,
        };
        let mut cpu_model = model.clone();
        let mut gpu_model = model.clone();
        let started = std::time::Instant::now();
        let cpu_loss = cpu_model.train_epoch(&data, &config)?;
        let cpu_ms = started.elapsed().as_secs_f64() * 1000.0;
        let setup = std::time::Instant::now();
        let trainer = Trainer::select_for_model(&json!("gpu"), &model, data.len(), config.batch)?;
        let setup_ms = setup.elapsed().as_secs_f64() * 1000.0;
        let gpu = trainer.gpu.as_ref().unwrap();
        let max_rows = gpu.max_rows(&model)?;
        let started = std::time::Instant::now();
        let gpu_loss = gpu_model.train_epoch_with(&data, &config, &trainer)?;
        let gpu_ms = started.elapsed().as_secs_f64() * 1000.0;
        let difference = cpu_model
            .weights
            .iter()
            .zip(&gpu_model.weights)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        println!(
            "{} parameters, {} rows, batch {}: CPU epoch {cpu_ms:.3} ms loss {cpu_loss:.8}; GPU setup {setup_ms:.3} ms, epoch {gpu_ms:.3} ms loss {gpu_loss:.8}; max weight delta {difference:e}; planned max rows {rows}/{max_rows}, bufferBytes {}, DXGI usage {:?}",
            model.params(),
            data.len(),
            config.batch,
            gpu.bytes(),
            gpu.usage()
        );
        assert!((cpu_loss - gpu_loss).abs() < 2e-4);
        assert!(difference < 1e-4);
        assert_ne!(cpu_model.weights, model.weights);
        assert_ne!(gpu_model.weights, model.weights);
        assert_eq!(cpu_model.epochs, gpu_model.epochs);
        assert_eq!(cpu_model.rng_state, gpu_model.rng_state);
        Ok(())
    }
}
