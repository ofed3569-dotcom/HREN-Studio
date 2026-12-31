// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Hardware-only DirectCompute 5.0. One device and a bounded pair of reusable
//! buffers live on the training thread for one job, never in the saved project.

use super::{BINS, Forward, MAX_LABELS, MAX_PARAMS, MAX_WIDTH, Network, valid_width};
#[cfg(test)]
use super::{Layout, input_size};
use anyhow::{Context, Result, ensure};
use std::sync::OnceLock;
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

pub(super) const ROWS: usize = 256;
const MAX_INPUTS: usize = BINS * 2;
const HEADER: usize = 5;
const WORDS: usize = HEADER + 2 * MAX_PARAMS + ROWS * (MAX_INPUTS + MAX_WIDTH * 2 + MAX_LABELS);
const BYTES: u32 = (WORDS * size_of::<f32>()) as u32;

struct Shape {
    classes: usize,
    params: usize,
    hidden: usize,
    logits: usize,
    gradient: usize,
}

pub(super) struct Pass {
    data: Vec<f32>,
    shape: Shape,
    pub(super) output: Vec<Forward>,
}

pub(super) struct Gpu {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    adapter: Option<IDXGIAdapter3>,
    name: String,
    work: ID3D11Buffer,
    view: ID3D11UnorderedAccessView,
    readback: ID3D11Buffer,
    shaders: [ID3D11ComputeShader; 3],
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

fn bytecode() -> Result<&'static [Vec<u8>; 3]> {
    static CACHE: OnceLock<[Vec<u8>; 3]> = OnceLock::new();
    if let Some(s) = CACHE.get() {
        return Ok(s);
    }
    let compiled = [
        compile(s!("project"))?,
        compile(s!("backprop"))?,
        compile(s!("reduce_gradients"))?,
    ];
    Ok(CACHE.get_or_init(|| compiled))
}

fn adapters() -> Result<Vec<(u64, String, IDXGIAdapter1)>> {
    // SAFETY: DXGI returns owned COM references and fixed-size adapter descriptions.
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
        let mut list = Vec::new();
        for index in 0..u32::MAX {
            let Ok(a) = factory.EnumAdapters1(index) else {
                break;
            };
            let Ok(d) = a.GetDesc1() else { continue };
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
            let headroom = a
                .cast::<IDXGIAdapter3>()
                .ok()
                .as_ref()
                .and_then(memory)
                .filter(|info| info.Budget > 0)
                .map_or(d.DedicatedVideoMemory as u64, |info| {
                    info.Budget.saturating_sub(info.CurrentUsage)
                });
            list.push((headroom, String::from_utf16_lossy(&d.Description[..end]), a));
        }
        list.sort_by_key(|item| std::cmp::Reverse(item.0));
        Ok(list)
    }
}

fn memory(adapter: &IDXGIAdapter3) -> Option<DXGI_QUERY_VIDEO_MEMORY_INFO> {
    let mut info = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
    // SAFETY: node zero and a valid output struct. Usage applies to this process.
    unsafe { adapter.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut info) }.ok()?;
    Some(info)
}

fn check_budget(budget: u64, usage: u64) -> Result<()> {
    ensure!(
        budget == 0 || budget.saturating_sub(usage) >= u64::from(BYTES) * 2 + 8 * 1024 * 1024,
        "gpu_memory"
    );
    Ok(())
}

impl Gpu {
    pub(crate) fn open() -> Result<Self> {
        let mut exhausted = false;
        for (_, name, adapter) in adapters().context("gpu_unavailable")? {
            match Self::create(&adapter, name) {
                Ok(gpu) => return Ok(gpu),
                Err(e) => {
                    exhausted |= e.to_string() == "gpu_memory"
                        || e.downcast_ref::<windows::core::Error>()
                            .is_some_and(|e| e.code().0 as u32 == 0x8007000e);
                    #[cfg(test)]
                    eprintln!("DirectCompute: {e:#}");
                }
            }
        }
        anyhow::bail!(if exhausted {
            "gpu_memory"
        } else {
            "gpu_unavailable"
        })
    }

    fn create(a: &IDXGIAdapter1, name: String) -> Result<Self> {
        let adapter = a.cast::<IDXGIAdapter3>().ok();
        if let Some(info) = adapter.as_ref().and_then(memory) {
            check_budget(info.Budget, info.CurrentUsage)?;
        }
        let (mut device, mut context) = (None, None);
        // SAFETY: the adapter is explicitly hardware, with no WARP/reference fallback.
        unsafe {
            D3D11CreateDevice(
                a,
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
        let shaders = [shader(&code[0])?, shader(&code[1])?, shader(&code[2])?];
        let allocate = |desc: D3D11_BUFFER_DESC| -> Result<ID3D11Buffer> {
            let mut out = None;
            // SAFETY: no initial data, allocated size is the constant BYTES.
            unsafe { device.CreateBuffer(&desc, None, Some(&mut out))? }
            out.context("gpu_memory")
        };
        let work = allocate(D3D11_BUFFER_DESC {
            ByteWidth: BYTES,
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_UNORDERED_ACCESS.0 as u32,
            MiscFlags: D3D11_RESOURCE_MISC_BUFFER_STRUCTURED.0 as u32,
            StructureByteStride: 4,
            ..Default::default()
        })?;
        let readback = allocate(D3D11_BUFFER_DESC {
            ByteWidth: BYTES,
            Usage: D3D11_USAGE_STAGING,
            CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
            ..Default::default()
        })?;
        let mut view = None;
        // SAFETY: the default view spans the structured buffer.
        unsafe { device.CreateUnorderedAccessView(&work, None, Some(&mut view))? }
        let view = view.context("gpu_unavailable")?;
        Ok(Self {
            device,
            context,
            adapter,
            name,
            work,
            readback,
            view,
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
    pub(super) fn bytes(&self) -> u32 {
        BYTES
    }

    fn compute(
        &self,
        data: &mut [f32],
        write: usize,
        output: std::ops::Range<usize>,
        steps: &[(usize, u32)],
    ) -> Result<()> {
        ensure!(
            write > 0
                && write <= data.len()
                && data.len() <= WORDS
                && !output.is_empty()
                && output.end <= data.len(),
            "gpu_failed"
        );
        let region = |first: usize, last: usize| D3D11_BOX {
            left: (first * 4) as u32,
            right: (last * 4) as u32,
            bottom: 1,
            back: 1,
            ..Default::default()
        };
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        let ctx = &self.context;
        // SAFETY: all byte ranges are checked above. This context is private to the
        // training thread. Dispatch order separates writing and reading hidden deltas.
        unsafe {
            ctx.UpdateSubresource(
                &self.work,
                0,
                Some(&region(0, write)),
                data.as_ptr().cast(),
                0,
                0,
            );
            let views = [Some(self.view.clone())];
            ctx.CSSetUnorderedAccessViews(0, 1, Some(views.as_ptr()), None);
            for &(index, groups) in steps {
                ctx.CSSetShader(&self.shaders[index], None);
                ctx.Dispatch(groups, 1, 1);
            }
            ctx.CSSetUnorderedAccessViews(0, 1, Some([None].as_ptr()), None);
            ctx.CopySubresourceRegion(
                &self.readback,
                0,
                0,
                0,
                0,
                &self.work,
                0,
                Some(&region(output.start, output.end)),
            );
            ctx.Map(&self.readback, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
                .context("gpu_failed")?;
            if !mapped.pData.is_null() {
                std::ptr::copy_nonoverlapping(
                    mapped.pData.cast::<f32>(),
                    data[output.clone()].as_mut_ptr(),
                    output.len(),
                );
            }
            ctx.Unmap(&self.readback, 0);
            ensure!(!mapped.pData.is_null(), "gpu_failed");
            self.device.GetDeviceRemovedReason().context("gpu_failed")?;
        }
        ensure!(data[output].iter().all(|v| v.is_finite()), "gpu_failed");
        Ok(())
    }

    pub(super) fn forward(&self, model: &Network, rows: &[&[(usize, f32)]]) -> Result<Pass> {
        let n = rows.len();
        let inputs = model.input_count()?;
        let classes = model.labels.len();
        let width = model.width();
        let params = model.layout()?.params;
        ensure!(
            (1..=ROWS).contains(&n)
                && (1..=MAX_LABELS).contains(&classes)
                && (1..=MAX_INPUTS).contains(&inputs)
                && valid_width(width)
                && params <= MAX_PARAMS
                && params == model.weights.len(),
            "gpu_failed"
        );
        let x = HEADER + params;
        let hidden = x + inputs * n;
        let logits = hidden + n * width;
        let dh = logits + n * classes;
        let gradient = dh + n * width;
        let shape = Shape {
            classes,
            params,
            hidden,
            logits,
            gradient,
        };
        let mut data = vec![0.0; gradient + params];
        ensure!(data.len() <= WORDS, "gpu_failed");
        data[..HEADER].copy_from_slice(&[
            n as f32,
            inputs as f32,
            classes as f32,
            params as f32,
            width as f32,
        ]);
        data[HEADER..x].copy_from_slice(&model.weights);
        for (i, &sample) in rows.iter().enumerate() {
            for &(j, v) in sample {
                ensure!(j < inputs, "gpu_failed");
                data[x + i * inputs + j] = v;
            }
        }
        self.compute(&mut data, shape.hidden, shape.hidden..dh, &[(0, n as u32)])?;
        let mut output = Vec::with_capacity(n);
        for i in 0..n {
            let start = shape.hidden + i * width;
            let mut hidden = [0.0; MAX_WIDTH];
            hidden[..width].copy_from_slice(&data[start..start + width]);
            let start = shape.logits + i * classes;
            let mut scores = [0.0; MAX_LABELS];
            scores[..classes].copy_from_slice(&data[start..start + classes]);
            output.push(model.complete_forward(hidden, scores));
        }
        Ok(Pass {
            data,
            shape,
            output,
        })
    }

    pub(super) fn backward(
        &self,
        mut pass: Pass,
        deltas: &[[f32; MAX_LABELS]],
        gradient: &mut [f32],
    ) -> Result<()> {
        let shape = pass.shape;
        let n = pass.output.len();
        ensure!(
            gradient.len() == shape.params && n == deltas.len(),
            "gpu_failed"
        );
        for (i, row) in deltas.iter().enumerate() {
            let start = shape.logits + i * shape.classes;
            pass.data[start..start + shape.classes].copy_from_slice(&row[..shape.classes]);
        }
        self.compute(
            &mut pass.data,
            shape.logits + shape.classes * n,
            shape.gradient..shape.gradient + shape.params,
            &[(1, n as u32), (2, shape.params.div_ceil(128) as u32)],
        )?;
        for (total, part) in gradient.iter_mut().zip(&pass.data[shape.gradient..]) {
            *total += part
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
    use super::*;
    #[test]
    fn shaders_compile_and_budget_rejects_low_memory() {
        bytecode().unwrap();
        assert!(check_budget(64 << 20, 63 << 20).is_err());
        assert!(check_budget(64 << 20, 0).is_ok());
        assert!(check_budget(1, 2).is_err());
    }

    #[test]
    #[ignore = "requires a physical Direct3D 11 GPU"]
    fn hardware_sized_signal_and_reply_agree_with_cpu() -> Result<()> {
        use super::super::{Config, Sample, Trainer, parse_training_csv};
        use serde_json::json;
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
        // Cross the old 64-output and 32-hidden dimensions.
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
            let trainer =
                Trainer::select_for(&json!("gpu"), cpu.training_rows(&data)?, cpu.params())?;
            let config = Config {
                epochs: 1,
                rate: 0.01,
                batch: if kind == "signal" { 257 } else { 17 },
                optimizer: "sgd".into(),
                accumulation: 1,
                checkpoint: 0,
            };
            let x = cpu.train_epoch(&data, &config)?;
            let y = gpu.train_epoch_with(&data, &config, &trainer)?;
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
    fn hardware_gradients_and_optimizer_agree_with_cpu() -> Result<()> {
        use super::super::{Config, Sample, Trainer, features, parse_csv};
        use serde_json::json;
        let trainer = Trainer::select(&json!("gpu"), 60)?;
        let gpu = trainer.gpu.as_ref().unwrap();
        println!("Hardware {:?}", gpu.name());
        let data = parse_csv(include_str!("../../assets/helpdesk.csv"))?;
        for kind in ["word", "char", "hybrid"] {
            let original = Network::new(kind, &data, 42)?;
            let layout = Layout::new(input_size(kind)?, original.labels.len());
            let rows = data
                .iter()
                .map(|s| features(kind, &s.text))
                .collect::<Vec<_>>();
            let refs = rows.iter().map(Vec::as_slice).collect::<Vec<_>>();
            let pass = gpu.forward(&original, &refs)?;
            let mut reference = vec![0.0; layout.params];
            let mut measured = reference.clone();
            let mut deltas = vec![];
            for ((input, sample), forward) in rows.iter().zip(&data).zip(&pass.output) {
                let target = original.labels.binary_search(&sample.label).unwrap();
                let cpu = original.forward(&layout, input);
                for (a, b) in cpu.scores.iter().zip(&forward.scores) {
                    assert!((a - b).abs() < 2e-6, "{a} {b}")
                }
                original.accumulate_gradient(&layout, input, target, &cpu, &mut reference);
                let mut d = forward.probabilities;
                d[target] -= 1.0;
                deltas.push(d);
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
                let mut a = original.clone();
                let mut b = original.clone();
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
}
