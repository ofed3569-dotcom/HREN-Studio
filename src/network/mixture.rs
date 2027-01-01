// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Joint training of a dense mixture with an input-conditioned neural gate.

#[cfg(test)]
use super::{BINS, features};
use super::{
    Config, Encoding, Forward, HIDDEN, Layout, MAX_LABELS, MAX_TEXT, MAX_TOTAL_EPOCHS, Network,
    Sample, input_size, random, validate_dataset,
};
use anyhow::{Context, Result, bail, ensure};

const MAX_EXPERTS: usize = 8;
const MAX_EPOCHS: usize = 32;
const MAX_SAMPLES: usize = 2_000;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_WORK: u64 = 2_000_000_000;
const BATCH: usize = 16;
const RATE: f32 = 0.01;
const SEED: u64 = 0x4845_4e47_4154_4501;
const KINDS: [&str; 3] = ["word", "char", "hybrid"];
const FEATURE_SLOTS: usize = 2 * KINDS.len();
const GATE_SLOT: usize = 2;

fn gate_labels(count: usize) -> Vec<String> {
    (1..=count).map(|i| format!("expert-{i}")).collect()
}

fn validate_experts(experts: &[&Network]) -> Result<()> {
    ensure!(
        (2..=MAX_EXPERTS).contains(&experts.len()),
        "Mixture requires between 2 and {MAX_EXPERTS} experts"
    );
    for expert in experts {
        expert.validate()?;
        ensure!(
            super::data::is_text_kind(&expert.kind),
            "Mixtures require text classifiers"
        );
        ensure!(
            expert.labels == experts[0].labels,
            "Mixture experts must share the same ordered class labels"
        );
    }
    Ok(())
}

struct Shape {
    slot: usize,
    layout: Layout,
}

impl Shape {
    fn new(model: &Network) -> Result<Self> {
        let kind_slot = KINDS
            .iter()
            .position(|&kind| kind == model.kind.as_str())
            .ok_or_else(|| anyhow::anyhow!("Invalid mixture feature kind"))?;
        let slot = kind_slot
            + if model.feature_encoding.is_legacy() {
                0
            } else {
                KINDS.len()
            };
        Ok(Self {
            slot,
            layout: model.layout()?,
        })
    }

    fn layout(&self) -> Layout {
        self.layout.clone()
    }

    // Approximate scalar work of forward projection and backpropagation.
    fn sample_work(&self, input_len: usize) -> u64 {
        let first = &self.layout.layers[0];
        let mut work = first.output as u64 * (2 * input_len as u64 + 4);
        for layer in &self.layout.layers[1..] {
            work += 3 * layer.input as u64 * layer.output as u64;
            if layer.activation.is_some() {
                work += 4 * layer.output as u64;
            }
            if layer.residual {
                work += 2 * layer.output as u64;
            }
        }
        work
    }
}

struct PreparedSample {
    inputs: [Vec<(usize, f32)>; FEATURE_SLOTS],
    target: usize,
}

fn prepare(
    samples: &[Sample],
    labels: &[String],
    shapes: &[Shape],
    gate: &Shape,
    epochs: usize,
    stop: &impl Fn() -> bool,
) -> Result<Vec<PreparedSample>> {
    let labels_in_data = validate_dataset(samples)?;
    for label in labels_in_data {
        ensure!(
            labels
                .binary_search_by(|known| known.as_str().cmp(label))
                .is_ok(),
            "Unknown label in mixture training data: {label}"
        );
    }
    let bytes: usize = samples
        .iter()
        .map(|sample| sample.text.len() + sample.label.len())
        .sum();
    ensure!(bytes <= MAX_BYTES, "Mixture dataset exceeds 4 MiB");
    let mut used = [false; FEATURE_SLOTS];
    used[GATE_SLOT] = true;
    for shape in shapes {
        used[shape.slot] = true;
    }
    // Adam updates all parameters. Estimate their work in addition to the sparse passes.
    let params: usize = shapes
        .iter()
        .map(|shape| shape.layout.params)
        .sum::<usize>()
        + gate.layout.params;
    let mut work = (samples.len().div_ceil(BATCH) as u64) * (params as u64) * 8;
    ensure!(
        work * epochs as u64 <= MAX_WORK,
        "Mixture training exceeds the CPU work limit"
    );
    let mut prepared = Vec::new();
    prepared
        .try_reserve_exact(samples.len())
        .context("memory")?;
    for sample in samples {
        check_cancel(stop)?;
        let inputs = std::array::from_fn(|slot| {
            if used[slot] {
                let encoding = if slot < KINDS.len() {
                    Encoding::Legacy
                } else {
                    Encoding::OrderedV2
                };
                encoding.text(KINDS[slot % KINDS.len()], &sample.text)
            } else {
                Vec::new()
            }
        });
        work += gate.sample_work(inputs[GATE_SLOT].len());
        work += shapes
            .iter()
            .map(|shape| shape.sample_work(inputs[shape.slot].len()))
            .sum::<u64>();
        ensure!(
            work * epochs as u64 <= MAX_WORK,
            "Mixture training exceeds the CPU work limit"
        );
        let target = labels.binary_search(&sample.label).map_err(|_| {
            anyhow::anyhow!("Unknown label in mixture training data: {}", sample.label)
        })?;
        prepared.push(PreparedSample { inputs, target });
    }
    Ok(prepared)
}

fn check_cancel(stop: &impl Fn() -> bool) -> Result<()> {
    if stop() {
        bail!("cancelled");
    }
    Ok(())
}

fn log_probability(forward: &Forward, class: usize) -> f64 {
    f64::from(forward.scores[class]) - f64::from(forward.max_score) - f64::from(forward.log_sum)
}

// Compute target-class mixture likelihood in log space. Responsibilities are
// normalized joint probabilities of expert choice and the observed class.
fn objective(gate: &Forward, forwards: &[Forward], target: usize) -> (f64, [f64; MAX_EXPERTS]) {
    let mut responsibilities = [0.0; MAX_EXPERTS];
    let active = &mut responsibilities[..forwards.len()];
    for (i, forward) in forwards.iter().enumerate() {
        active[i] = log_probability(gate, i) + log_probability(forward, target);
    }
    let max_joint = active.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let mut sum = 0.0;
    for joint in active.iter_mut() {
        *joint = (*joint - max_joint).exp();
        sum += *joint;
    }
    for value in active {
        *value /= sum;
    }
    (-(max_joint + sum.ln()), responsibilities)
}

fn gate_deltas(gate: &Forward, responsibilities: &[f64]) -> [f32; MAX_LABELS] {
    let mut deltas = gate.probabilities;
    for (delta, &responsibility) in deltas.iter_mut().zip(responsibilities) {
        *delta -= responsibility as f32;
    }
    deltas
}

fn expert_deltas(forward: &Forward, target: usize, responsibility: f64) -> [f32; MAX_LABELS] {
    let mut deltas = forward.probabilities;
    deltas[target] -= 1.0;
    for delta in &mut deltas {
        *delta *= responsibility as f32;
    }
    deltas
}

/// Train the gate and all experts jointly on the target-class mixture NLL.
/// The gate is initialized deterministically, with a positional label for each
/// expert. The entire update is committed to the caller's experts on success.
pub fn train(
    experts: &mut [Network],
    samples: &[Sample],
    epochs: usize,
    stop: impl Fn() -> bool,
    progress: impl Fn(usize, f32),
) -> Result<Network> {
    train_with(
        experts,
        samples,
        epochs,
        stop,
        progress,
        &super::Trainer::default(),
    )
}

pub(crate) fn train_with(
    experts: &mut [Network],
    samples: &[Sample],
    epochs: usize,
    stop: impl Fn() -> bool,
    progress: impl Fn(usize, f32),
    trainer: &super::Trainer,
) -> Result<Network> {
    check_cancel(&stop)?;
    ensure!(
        (1..=MAX_EPOCHS).contains(&epochs),
        "Mixture epochs must be between 1 and {MAX_EPOCHS}"
    );
    ensure!(
        (1..=MAX_SAMPLES).contains(&samples.len()),
        "Mixture requires between 1 and {MAX_SAMPLES} samples"
    );
    validate_experts(&experts.iter().collect::<Vec<_>>())?;
    for expert in experts.iter() {
        ensure!(
            expert.epochs <= MAX_TOTAL_EPOCHS - epochs,
            "Expert would exceed the total epoch limit"
        );
    }
    let mut gate = Network::initialize(
        "hybrid",
        gate_labels(experts.len()),
        SEED,
        input_size("hybrid")?,
    )?;
    let gate_shape = Shape::new(&gate)?;
    let shapes: Vec<Shape> = experts.iter().map(Shape::new).collect::<Result<_>>()?;
    let prepared = prepare(
        samples,
        &experts[0].labels,
        &shapes,
        &gate_shape,
        epochs,
        &stop,
    )?;
    let layouts: Vec<Layout> = shapes.iter().map(|shape| shape.layout()).collect();
    let gate_layout = gate_shape.layout();
    #[cfg(windows)]
    let gpu_rows = if let Some(gpu) = &trainer.gpu {
        let mut limit = gpu.max_rows(&gate)?;
        for model in experts.iter() {
            limit = limit.min(gpu.max_rows(model)?);
        }
        ensure!(limit > 0, "gpu_memory");
        limit
    } else {
        BATCH
    };
    let mut candidates = experts
        .iter()
        .map(Network::try_clone_model)
        .collect::<Result<Vec<_>>>()?;
    let mut gradients: Vec<Vec<f32>> = layouts
        .iter()
        .map(|layout| super::zeros(layout.params))
        .collect::<Result<_>>()?;
    let mut gate_gradient = super::zeros(gate_layout.params)?;
    let mut order: Vec<usize> = (0..prepared.len()).collect();
    let mut forwards = Vec::with_capacity(experts.len());
    let config = Config {
        epochs,
        batch: BATCH,
        rate: RATE,
        optimizer: "adam".into(),
        accumulation: 1,
        checkpoint: 0,
    };
    for epoch in 1..=epochs {
        check_cancel(&stop)?;
        // Reset to the canonical order before shuffling each epoch.
        order
            .iter_mut()
            .enumerate()
            .for_each(|(i, index)| *index = i);
        for i in (1..order.len()).rev() {
            let j = (random(&mut gate.rng_state) % ((i + 1) as u64)) as usize;
            order.swap(i, j);
        }
        let mut loss = 0.0;
        let mut expert_losses = [0.0; MAX_EXPERTS];
        for group in order.chunks(BATCH) {
            gate_gradient.fill(0.0);
            gradients.iter_mut().for_each(|gradient| gradient.fill(0.0));
            #[cfg(windows)]
            if let Some(gpu) = &trainer.gpu {
                // All passes within an optimizer group use the same weights.
                // A large architecture may require smaller physical GPU chunks.
                for chunk in group.chunks(gpu_rows) {
                    check_cancel(&stop)?;
                    let rows = |slot: usize| {
                        chunk
                            .iter()
                            .map(|&index| prepared[index].inputs[slot].as_slice())
                            .collect::<Vec<_>>()
                    };
                    let gp = gpu.forward(&gate, &rows(GATE_SLOT))?;
                    let mut passes = Vec::with_capacity(candidates.len());
                    for (model, shape) in candidates.iter().zip(&shapes) {
                        check_cancel(&stop)?;
                        passes.push(gpu.forward(model, &rows(shape.slot))?);
                    }
                    let mut gd = Vec::with_capacity(chunk.len());
                    let mut ed = vec![Vec::with_capacity(chunk.len()); passes.len()];
                    for (j, &index) in chunk.iter().enumerate() {
                        check_cancel(&stop)?;
                        let target = prepared[index].target;
                        forwards.clear();
                        // GPU Forward values carry scores and no CPU layer states.
                        forwards.extend(passes.iter().map(|pass| pass.output[j].clone()));
                        let (sample_loss, responsibilities) =
                            objective(&gp.output[j], &forwards, target);
                        ensure!(sample_loss.is_finite(), "gpu_failed");
                        loss += sample_loss.max(0.0);
                        gd.push(gate_deltas(
                            &gp.output[j],
                            &responsibilities[..passes.len()],
                        ));
                        for (i, f) in forwards.iter().enumerate() {
                            expert_losses[i] -= log_probability(f, target);
                            ed[i].push(expert_deltas(f, target, responsibilities[i]));
                        }
                    }
                    check_cancel(&stop)?;
                    gpu.backward(gp, &gd, &mut gate_gradient)?;
                    for ((pass, deltas), gradient) in
                        passes.into_iter().zip(&ed).zip(&mut gradients)
                    {
                        check_cancel(&stop)?;
                        gpu.backward(pass, deltas, gradient)?;
                    }
                }
            }

            if !trainer.is_gpu() {
                for &index in group {
                    check_cancel(&stop)?;
                    let sample = &prepared[index];
                    let gate_input = &sample.inputs[GATE_SLOT];
                    let gate_forward = gate.forward(&gate_layout, gate_input)?;
                    forwards.clear();
                    for (i, model) in candidates.iter().enumerate() {
                        forwards.push(model.forward(&layouts[i], &sample.inputs[shapes[i].slot])?);
                    }
                    let (sample_loss, responsibilities) =
                        objective(&gate_forward, &forwards, sample.target);
                    ensure!(sample_loss.is_finite(), "Mixture loss is not finite");
                    loss += sample_loss.max(0.0);
                    let deltas = gate_deltas(&gate_forward, &responsibilities[..candidates.len()]);
                    gate.accumulate_logits_gradient(
                        &gate_layout,
                        gate_input,
                        &gate_forward,
                        &deltas,
                        &mut gate_gradient,
                    )?;
                    for (i, model) in candidates.iter().enumerate() {
                        let forward = &forwards[i];
                        expert_losses[i] -= log_probability(forward, sample.target);
                        let deltas = expert_deltas(forward, sample.target, responsibilities[i]);
                        model.accumulate_logits_gradient(
                            &layouts[i],
                            &sample.inputs[shapes[i].slot],
                            forward,
                            &deltas,
                            &mut gradients[i],
                        )?;
                    }
                }
            }
            check_cancel(&stop)?;
            gate.apply_gradient(&gate_gradient, group.len(), &config)?;
            for (model, gradient) in candidates.iter_mut().zip(&gradients) {
                model.apply_gradient(gradient, group.len(), &config)?;
            }
        }
        let mean = (loss / prepared.len() as f64) as f32;
        gate.epochs += 1;
        gate.loss = Some(mean);
        gate.validate()?;
        for (i, model) in candidates.iter_mut().enumerate() {
            model.epochs += 1;
            model.loss = Some((expert_losses[i] / prepared.len() as f64) as f32);
            model.validate()?;
        }
        progress(epoch, mean);
    }
    check_cancel(&stop)?;
    for (expert, candidate) in experts.iter_mut().zip(candidates) {
        *expert = candidate;
    }
    Ok(gate)
}

/// Return the class distribution and the gate coefficients in expert order.
pub fn predict(gate: &Network, experts: &[&Network], text: &str) -> Result<(Vec<f32>, Vec<f32>)> {
    validate_experts(experts)?;
    gate.validate()?;
    ensure!(
        gate.kind == "hybrid"
            && gate.architecture() == super::Architecture::dense_tanh(HIDDEN)
            && gate.labels == gate_labels(experts.len())
            && gate.epochs > 0,
        "Invalid mixture gate"
    );
    ensure!(
        experts.iter().all(|model| model.epochs > 0),
        "Mixture expert is untrained"
    );
    ensure!(
        text.len() <= MAX_TEXT,
        "Input exceeds {MAX_TEXT} UTF-8 bytes"
    );
    let coefficients = gate.predict(text)?;
    let mut distribution = vec![0.0f64; experts[0].labels.len()];
    for (&coefficient, model) in coefficients.iter().zip(experts) {
        let probabilities = model.predict(text)?;
        for (sum, p) in distribution.iter_mut().zip(probabilities) {
            *sum += f64::from(coefficient) * f64::from(p);
        }
    }
    Ok((
        distribution.into_iter().map(|p| p as f32).collect(),
        coefficients,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mixture_accepts_sized_text_experts_and_rejects_signal_kinds() -> Result<()> {
        let samples = dataset();
        let mut experts = vec![
            Network::new_sized("word", &samples, 3, 64)?,
            Network::new_sized("hybrid", &samples, 4, 128)?,
        ];
        let gate = train(&mut experts, &samples, 2, || false, |_, _| {})?;
        assert_eq!(gate.width(), HIDDEN);
        let refs: Vec<_> = experts.iter().collect();
        let (p, g) = predict(&gate, &refs, "apple fruit")?;
        assert_eq!(p.len(), 2);
        assert_eq!(g.len(), 2);
        let signal_rows = super::super::parse_training_csv(
            "in:x,label\n-1,food\n1,transport",
            "signal-classifier",
        )?;
        experts[1] = Network::new("signal-classifier", &signal_rows, 5)?;
        assert!(train(&mut experts, &samples, 1, || false, |_, _| {}).is_err());
        Ok(())
    }
    use crate::network::softmax;
    use std::cell::{Cell, RefCell};

    fn forward_for_scores(scores: &[f32]) -> Forward {
        let mut logits = [0.0; MAX_LABELS];
        logits[..scores.len()].copy_from_slice(scores);
        let mut probabilities = [0.0; MAX_LABELS];
        let (max_score, log_sum) = softmax(scores, &mut probabilities[..scores.len()]);
        Forward {
            states: vec![],
            scores: logits,
            probabilities,
            max_score,
            log_sum,
        }
    }

    fn reference_loss(gate: &[f64], experts: &[[f64; 2]], target: usize) -> f64 {
        let soft = |scores: &[f64], class: usize| {
            scores[class].exp() / scores.iter().map(|score| score.exp()).sum::<f64>()
        };
        let mixture = experts
            .iter()
            .enumerate()
            .map(|(i, expert)| soft(gate, i) * soft(expert, target))
            .sum::<f64>();
        -mixture.ln()
    }

    #[test]
    fn mixture_logit_gradients_match_finite_differences() {
        let mut gate = [0.3f64, -0.5];
        let mut experts = [[-0.1f64, 0.7], [0.4, -0.2]];
        let gate_forward = forward_for_scores(&gate.map(|x| x as f32));
        let forwards: Vec<_> = experts
            .iter()
            .map(|row| forward_for_scores(&row.map(|x| x as f32)))
            .collect();
        let (loss, responsibilities) = objective(&gate_forward, &forwards, 1);
        assert!((loss - reference_loss(&gate, &experts, 1)).abs() < 1e-6);
        let step = 1e-5;
        let deltas = gate_deltas(&gate_forward, &responsibilities[..2]);
        for i in 0..2 {
            gate[i] += step;
            let plus = reference_loss(&gate, &experts, 1);
            gate[i] -= 2.0 * step;
            let minus = reference_loss(&gate, &experts, 1);
            gate[i] += step;
            assert!((f64::from(deltas[i]) - (plus - minus) / (2.0 * step)).abs() < 1e-6);
        }
        for i in 0..2 {
            let deltas = expert_deltas(&forwards[i], 1, responsibilities[i]);
            for class in 0..2 {
                experts[i][class] += step;
                let plus = reference_loss(&gate, &experts, 1);
                experts[i][class] -= 2.0 * step;
                let minus = reference_loss(&gate, &experts, 1);
                experts[i][class] += step;
                assert!((f64::from(deltas[class]) - (plus - minus) / (2.0 * step)).abs() < 1e-6);
            }
        }
    }

    // A scalar f64 forward evaluation for the parameter finite-difference check.
    fn reference_scores(model: &Network, input: &[(usize, f32)]) -> [f64; 2] {
        let layout = Shape::new(model).unwrap().layout();
        let hidden: [f64; HIDDEN] = std::array::from_fn(|h| {
            let weighted: f64 = input
                .iter()
                .map(|&(i, x)| f64::from(x) * f64::from(model.weights[i * HIDDEN + h]))
                .sum();
            (weighted + f64::from(model.weights[layout.hidden_bias + h])).tanh()
        });
        std::array::from_fn(|class| {
            let weighted: f64 = hidden
                .iter()
                .enumerate()
                .map(|(h, &value)| {
                    value * f64::from(model.weights[layout.output_weights + class * HIDDEN + h])
                })
                .sum();
            weighted + f64::from(model.weights[layout.output_bias + class])
        })
    }

    fn reference_model_loss(
        models: &[Network],
        inputs: &[Vec<(usize, f32)>],
        target: usize,
    ) -> f64 {
        let scores: Vec<_> = models
            .iter()
            .zip(inputs)
            .map(|(model, input)| reference_scores(model, input))
            .collect();
        reference_loss(&scores[0], &scores[1..], target)
    }

    #[test]
    fn joint_parameter_gradients_match_finite_differences_in_all_models() {
        let samples = dataset();
        let mut models = vec![
            Network::initialize("hybrid", gate_labels(2), 9, 2 * BINS).unwrap(),
            Network::new("word", &samples, 11).unwrap(),
            Network::new("char", &samples, 12).unwrap(),
        ];
        let inputs: Vec<_> = models
            .iter()
            .map(|model| features(&model.kind, "apple fruit"))
            .collect();
        let layouts: Vec<_> = models
            .iter()
            .map(|model| Shape::new(model).unwrap().layout())
            .collect();
        let forwards: Vec<_> = models
            .iter()
            .enumerate()
            .map(|(i, model)| model.forward(&layouts[i], &inputs[i]).unwrap())
            .collect();
        let (loss, responsibilities) = objective(&forwards[0], &forwards[1..], 0);
        assert!((loss - reference_model_loss(&models, &inputs, 0)).abs() < 1e-6);
        for i in 0..models.len() {
            let layout = &layouts[i];
            let mut gradient = vec![0.0; layout.params];
            let deltas = if i == 0 {
                gate_deltas(&forwards[0], &responsibilities[..2])
            } else {
                expert_deltas(&forwards[i], 0, responsibilities[i - 1])
            };
            models[i]
                .accumulate_logits_gradient(
                    layout,
                    &inputs[i],
                    &forwards[i],
                    &deltas,
                    &mut gradient,
                )
                .unwrap();
            let indices = [
                inputs[i][0].0 * HIDDEN + 3,
                layout.hidden_bias + 3,
                layout.output_weights + 5,
                layout.output_bias + 1,
            ];
            for index in indices {
                let initial = models[i].weights[index];
                let plus_weight = initial + 1e-3;
                let minus_weight = initial - 1e-3;
                models[i].weights[index] = plus_weight;
                let plus = reference_model_loss(&models, &inputs, 0);
                models[i].weights[index] = minus_weight;
                let minus = reference_model_loss(&models, &inputs, 0);
                models[i].weights[index] = initial;
                let numerical = (plus - minus) / f64::from(plus_weight - minus_weight);
                assert!(
                    (f64::from(gradient[index]) - numerical).abs() < 3e-5,
                    "model {i}, parameter {index}"
                );
            }
        }
    }

    #[test]
    fn mixture_likelihood_survives_probability_underflow() {
        let gate = forward_for_scores(&[1000.0, -1000.0]);
        let experts = [
            forward_for_scores(&[1000.0, -1000.0]),
            forward_for_scores(&[-1000.0, 1000.0]),
        ];
        let (loss, responsibilities) = objective(&gate, &experts, 1);
        assert_eq!(experts[0].probabilities[1], 0.0);
        assert_eq!(gate.probabilities[1], 0.0);
        assert!((loss - (2000.0 - 2.0f64.ln())).abs() < 1e-9);
        assert_eq!(&responsibilities[..2], &[0.5, 0.5]);
    }

    fn dataset() -> Vec<Sample> {
        [
            ("apple fruit", "food"),
            ("apple sweet", "food"),
            ("apple red", "food"),
            ("apple green", "food"),
            ("train rail", "transport"),
            ("train fast", "transport"),
            ("train blue", "transport"),
            ("train station", "transport"),
        ]
        .into_iter()
        .map(|(text, label)| Sample {
            text: text.into(),
            label: label.into(),
        })
        .collect()
    }

    fn specialized(samples: &[Sample]) -> Vec<Network> {
        (0..2)
            .map(|i| {
                let mut model = Network::new("word", samples, 10 + i as u64).unwrap();
                model.weights.fill(0.0);
                let bias = Shape::new(&model).unwrap().layout().output_bias;
                model.weights[bias + i] = 2.0;
                model.weights[bias + 1 - i] = -2.0;
                model
            })
            .collect()
    }

    #[test]
    fn learns_jointly_with_input_conditioned_gate_and_repeats() {
        let samples = dataset();
        let mut experts = specialized(&samples);
        let initial = experts.clone();
        let mut repeat = experts.clone();
        let progress = RefCell::new(Vec::new());
        let gate = train(
            &mut experts,
            &samples,
            24,
            || false,
            |epoch, loss| progress.borrow_mut().push((epoch, loss)),
        )
        .unwrap();
        let repeat_gate = train(&mut repeat, &samples, 24, || false, |_, _| {}).unwrap();
        let progress = progress.into_inner();
        assert_eq!(progress.first().unwrap().0, 1);
        assert_eq!(progress.last().unwrap().0, 24);
        assert!(progress.last().unwrap().1 < progress.first().unwrap().1 * 0.6);
        assert_eq!(
            serde_json::to_string(&experts).unwrap(),
            serde_json::to_string(&repeat).unwrap()
        );
        assert_eq!(
            serde_json::to_string(&gate).unwrap(),
            serde_json::to_string(&repeat_gate).unwrap()
        );
        assert_eq!(gate.labels, gate_labels(2));
        for (initial, trained) in initial.iter().zip(&experts) {
            assert_ne!(initial.weights, trained.weights);
            assert_eq!(trained.epochs, 24);
        }
        let refs: Vec<_> = experts.iter().collect();
        let (food, food_gate) = predict(&gate, &refs, "apple fruit").unwrap();
        let (transport, transport_gate) = predict(&gate, &refs, "train rail").unwrap();
        assert!(food_gate[0] > 0.5 && transport_gate[1] > 0.5);
        assert!(food[0] > 0.5 && transport[1] > 0.5);
        assert!((food.iter().sum::<f32>() - 1.0).abs() < 1e-6);
        for (class, &p) in food.iter().enumerate() {
            let expected: f32 = experts
                .iter()
                .zip(&food_gate)
                .map(|(model, &g)| g * model.predict("apple fruit").unwrap()[class])
                .sum();
            assert!((p - expected).abs() < 1e-6);
        }
    }

    #[test]
    fn cancellation_rolls_back_every_expert() {
        let samples = dataset();
        let mut experts = specialized(&samples);
        let before = serde_json::to_vec(&experts).unwrap();
        let cancelled = Cell::new(false);
        let error = train(
            &mut experts,
            &samples,
            2,
            || cancelled.get(),
            |_, _| cancelled.set(true),
        )
        .unwrap_err();
        assert_eq!(error.to_string(), "cancelled");
        assert_eq!(serde_json::to_vec(&experts).unwrap(), before);
    }

    #[test]
    fn rejects_bad_limits_incompatible_labels_and_gate() {
        let samples = dataset();
        let mut experts = specialized(&samples);
        assert!(train(&mut experts[..1], &samples, 1, || false, |_, _| {}).is_err());
        assert!(train(&mut experts, &samples, 33, || false, |_, _| {}).is_err());
        let oversized = vec![samples[0].clone(); MAX_SAMPLES + 1];
        assert!(train(&mut experts, &oversized, 1, || false, |_, _| {}).is_err());
        experts[1].labels[1] = "unknown".into();
        assert!(train(&mut experts, &samples, 1, || false, |_, _| {}).is_err());
        let mut experts = specialized(&samples);
        let mut gate = train(&mut experts, &samples, 1, || false, |_, _| {}).unwrap();
        gate.labels[0] = "a".into();
        let refs: Vec<_> = experts.iter().collect();
        assert!(predict(&gate, &refs, "text").is_err());
    }
}
