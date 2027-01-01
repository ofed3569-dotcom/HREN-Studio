// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

use super::*;
use serde_json::json;

fn cfg() -> Config {
    Config {
        epochs: 40,
        batch: 3,
        rate: 0.02,
        optimizer: "adam".into(),
        accumulation: 1,
        checkpoint: 0,
    }
}

fn regression_data() -> Vec<Sample> {
    let mut rows = vec![];
    for x in [-0.8f32, 0.0, 0.8] {
        for y in [-0.8f32, 0.0, 0.8] {
            rows.push(Sample {
                text: json!({"x": x, "y": y}).to_string(),
                label: json!({"sum": (x+y)*0.4, "difference": (x-y)*0.4}).to_string(),
            });
        }
    }
    rows
}

#[test]
fn ordered_features_separate_old_collisions_and_word_order() -> Result<()> {
    let rows = [
        Sample {
            text: "track".into(),
            label: "delivery".into(),
        },
        Sample {
            text: "receipt".into(),
            label: "billing".into(),
        },
    ];
    let arch = Architecture::dense_tanh(16);
    let old = Network::new_architecture("word", &rows, 17, arch.clone())?;
    assert_eq!(
        old.input_fingerprint("track")?,
        old.input_fingerprint("receipt")?
    );
    let mut model = Network::new_training_architecture("word", &rows, 17, arch.clone())?;
    assert_eq!(
        Network::estimate_training("word", &rows, &arch)?.inputs,
        2048
    );
    assert_eq!(
        model.params(),
        Network::estimate_training("word", &rows, &arch)?.params
    );
    assert_ne!(
        model.input_fingerprint("track")?,
        model.input_fingerprint("receipt")?
    );
    assert_eq!(
        model.input_fingerprint("TRACK")?,
        new_input_fingerprint("word", "track")?
    );
    for kind in ["word", "char", "hybrid"] {
        assert_ne!(
            new_input_fingerprint(kind, "refund before delivery")?,
            new_input_fingerprint(kind, "delivery before refund")?
        );
        assert_eq!(
            new_input_fingerprint(kind, "ВОЗВРАТ  заказа")?,
            new_input_fingerprint(kind, "возврат заказа")?
        );
    }
    let mut cfg = cfg();
    cfg.batch = 2;
    for _ in 0..40 {
        model.train_epoch(&rows, &cfg)?;
    }
    let assessment = model.assess(&rows, &|| false)?;
    assert_eq!(assessment.accuracy, Some(1.0));
    assert!(assessment.loss < 0.1, "{assessment:?}");
    Ok(())
}

#[test]
fn ordered_model_held_out_classification_and_exact_resumption() -> Result<()> {
    let rows = parse_csv(
        "text,label\ntrack shipment,delivery\ntrack parcel,delivery\ntrack order,delivery\nreceipt charge,billing\nreceipt payment,billing\nreceipt invoice,billing",
    )?;
    let held_out = parse_csv("text,label\ntrack package,delivery\nreceipt amount,billing")?;
    let architecture = Architecture::dense_tanh(16);
    let mut model = Network::new_training_architecture("word", &rows, 17, architecture)?;
    let mut cfg = cfg();
    cfg.batch = 6;
    let start = model.assess(&held_out, &|| false)?;
    for _ in 0..40 {
        model.train_epoch(&rows, &cfg)?;
    }
    let score = model.assess(&held_out, &|| false)?;
    println!(
        "ordered held-out loss {:.8} -> {:.8}, accuracy {:?} -> {:?}",
        start.loss, score.loss, start.accuracy, score.accuracy
    );
    assert_eq!(score.accuracy, Some(1.0));
    assert!(score.loss < start.loss, "{start:?} -> {score:?}");
    let serialized = serde_json::to_string(&model)?;
    let mut resumed: Network = serde_json::from_str(&serialized)?;
    resumed.validate()?;
    assert_eq!(
        model.predict("track package")?,
        resumed.predict("track package")?
    );
    model.train_epoch(&rows, &cfg)?;
    resumed.train_epoch(&rows, &cfg)?;
    assert_eq!(
        serde_json::to_string(&model)?,
        serde_json::to_string(&resumed)?
    );
    let mut invalid = resumed.clone();
    invalid.feature_encoding = Encoding::Legacy;
    assert!(invalid.validate().is_err());
    Ok(())
}

#[test]
fn stable_updates_prevent_wide_relu_regression_saturation() -> Result<()> {
    let rows = parse_training_csv("in:x,out:y\n1,0.2", "signal")?;
    let architecture = Architecture {
        family: Family::Dense,
        activation: Activation::Relu,
        layers: vec![4096],
    };
    let mut legacy = Network::new_architecture("signal", &rows, 42, architecture.clone())?;
    let mut stable = Network::new_training_architecture("signal", &rows, 42, architecture)?;
    assert_eq!(legacy.weights, stable.weights);
    let initial = stable.assess(&rows, &|| false)?;
    let mut cfg = cfg();
    cfg.rate = 0.01;
    cfg.batch = 1;
    assert_eq!(legacy.effective_rate(&cfg), 0.01);
    assert_eq!(stable.effective_rate(&cfg), 0.0003125);
    legacy.train_epoch(&rows, &cfg)?;
    assert_eq!(legacy.predict(r#"{"x":1}"#)?[0], -1.0);
    let legacy_score = legacy.assess(&rows, &|| false)?;
    for _ in 0..32 {
        stable.train_epoch(&rows, &cfg)?;
    }
    let score = stable.assess(&rows, &|| false)?;
    println!(
        "wide ReLU MSE initial {:.8}; legacy after one update {:.8}; stable after 32 updates {:.8}; requested rate {:.6}, effective {:.7}",
        initial.loss,
        legacy_score.loss,
        score.loss,
        cfg.rate,
        stable.effective_rate(&cfg)
    );
    assert!(score.loss < initial.loss * 0.3, "{initial:?} -> {score:?}");
    assert!(score.loss < 0.05, "{score:?}");
    assert!(score.accuracy.is_none());
    let before = legacy.predict(r#"{"x":1}"#)?;
    let weights = legacy.weights.clone();
    legacy.enable_stable_updates();
    legacy.validate()?;
    assert_eq!(before, legacy.predict(r#"{"x":1}"#)?);
    assert_eq!(weights, legacy.weights);
    Ok(())
}

#[test]
fn assessment_matches_fixed_weight_outputs_and_canonical_signals() -> Result<()> {
    let rows = regression_data();
    let model =
        Network::new_training_architecture("signal", &rows, 1, Architecture::dense_tanh(8))?;
    let score = model.assess(&rows, &|| false)?;
    let mut absolute = 0.0f64;
    let mut squared = 0.0f64;
    for row in &rows {
        let actual = model.predict(&row.text)?;
        let expected = data::parse_signals(&row.label)?;
        for (&actual, &expected) in actual.iter().zip(expected.values()) {
            let error = f64::from(actual) - f64::from(expected);
            absolute += error.abs();
            squared += error * error;
        }
    }
    let values = (rows.len() * model.labels.len()) as f64;
    assert_eq!(score.rows, rows.len());
    assert_eq!(score.loss, (squared / values) as f32);
    assert_eq!(score.mae, Some((absolute / values) as f32));
    assert_eq!(score.rmse, Some((squared / values).sqrt() as f32));
    assert_eq!(
        model.input_fingerprint(r#"{"x":-0.0,"y":0.5}"#)?,
        new_input_fingerprint("signal", r#"{"y":0.50,"x":0}"#)?
    );
    assert!(model.input_fingerprint(r#"{"y":0.5}"#).is_err());
    assert!(model.assess(&rows, &|| true).is_err());
    Ok(())
}

#[test]
fn ordered_reply_retains_context_and_assesses_expanded_rows() -> Result<()> {
    let rows = [
        Sample {
            text: "greet".into(),
            label: "hello friend".into(),
        },
        Sample {
            text: "thanks".into(),
            label: "you are welcome".into(),
        },
    ];
    let encoding = Encoding::OrderedV2;
    let left = ["first", "a", "b", "c"];
    let right = ["second", "a", "b", "c"];
    assert_eq!(
        Encoding::Legacy.reply("prompt", &left, 4),
        Encoding::Legacy.reply("prompt", &right, 4)
    );
    assert_ne!(
        encoding.reply("prompt", &left, 4),
        encoding.reply("prompt", &right, 4)
    );
    let model =
        Network::new_training_architecture("reply", &rows, 11, Architecture::dense_tanh(8))?;
    let score = model.assess(&rows, &|| false)?;
    assert_eq!(score.rows, 7);
    assert!(score.loss.is_finite() && score.accuracy.is_some());
    assert_eq!(
        model.input_fingerprint("greet")?,
        new_input_fingerprint("reply", "greet")?
    );
    Ok(())
}

#[test]
fn sequence_csv_predicts_the_next_observation() -> Result<()> {
    let rows = parse_sequence_csv("b,a\r\n0,0.1\r\n0.2,0.3\r\n-1,1\r\n")?;
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].text, r#"{"a":0.1,"b":0.0}"#);
    assert_eq!(rows[0].label, rows[1].text);
    assert_eq!(rows[1].label, r#"{"a":1.0,"b":-1.0}"#);
    for bad in [
        "a\n0",
        "a,a\n0,0\n1,1",
        "a\n0\nNaN",
        "a\n0\n1.01",
        "a\n0,1\n0",
    ] {
        assert!(parse_sequence_csv(bad).is_err(), "{bad}");
    }
    Ok(())
}

#[test]
fn mixture_uses_the_encoding_of_each_expert() -> Result<()> {
    let rows = parse_csv("text,label\ntrack,delivery\nreceipt,billing")?;
    let mut experts = [
        Network::new("word", &rows, 3)?,
        Network::new_training_architecture("word", &rows, 4, Architecture::dense_tanh(8))?,
    ];
    let before = experts[1].weights.clone();
    let gate = mixture::train(&mut experts, &rows, 2, || false, |_, _| {})?;
    assert_ne!(before, experts[1].weights);
    for expert in &experts {
        expert.validate()?;
    }
    let references: Vec<_> = experts.iter().collect();
    let (outputs, weights) = mixture::predict(&gate, &references, "track")?;
    assert!((outputs.iter().sum::<f32>() - 1.0).abs() < 1e-5);
    assert!((weights.iter().sum::<f32>() - 1.0).abs() < 1e-5);
    Ok(())
}

#[cfg(windows)]
#[test]
#[ignore = "requires a physical Direct3D 11 GPU"]
fn hardware_ordered_encoding_and_stable_updates_agree_with_cpu() -> Result<()> {
    let text = parse_csv(
        "text,label\ntrack delivery,delivery\nreceipt payment,billing\ntrack order,delivery",
    )?;
    let signal = regression_data();
    for (kind, width, rows) in [("hybrid", 16, text), ("signal", 256, signal)] {
        let architecture = Architecture::dense_tanh(width);
        let mut cpu = Network::new_training_architecture(kind, &rows, 31, architecture)?;
        let mut gpu = cpu.clone();
        let mut config = cfg();
        config.batch = 2;
        config.rate = 0.01;
        let trainer = Trainer::select_for_model(
            &json!("gpu"),
            &cpu,
            cpu.training_rows(&rows)?,
            config.batch,
        )?;
        let x = cpu.train_epoch(&rows, &config)?;
        let y = gpu.train_epoch_with(&rows, &config, &trainer)?;
        let delta = cpu
            .weights
            .iter()
            .zip(&gpu.weights)
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f32::max);
        println!(
            "{kind} stable Adam: loss difference {:e}, max weight difference {delta:e}",
            (x - y).abs()
        );
        assert!((x - y).abs() < 2e-4);
        assert!(delta < 1e-3);
        assert_eq!(cpu.rng_state, gpu.rng_state);
    }
    Ok(())
}

#[test]
fn csv_signal_schema_and_json_validation() -> Result<()> {
    let rows = parse_training_csv("in:b,in:a,out:z,out:a\r\n0.25,-0.5,0.3,-1\r\n", "signal")?;
    assert_eq!(rows[0].text, r#"{"a":-0.5,"b":0.25}"#);
    let target = data::parse_signals(&rows[0].label)?;
    assert_eq!(target["z"], 0.3);
    let model = Network::new("signal", &rows, 3)?;
    assert_eq!(model.input_names(), ["a", "b"]);
    assert_eq!(model.labels, ["a", "z"]);
    assert!(model.is_signal() && model.is_regression());
    assert_eq!(
        model.predict(r#"{"b":0.25,"a":-0.5}"#)?,
        model.predict_signals(&BTreeMap::from([("a".into(), -0.5), ("b".into(), 0.25)]))?
    );
    for invalid in [
        r#"{"a":0,"a":1,"b":0}"#,
        r#"{"a":0}"#,
        r#"{"a":0,"b":1,"c":0}"#,
        r#"{"a":2,"b":0}"#,
        r#"{"a":1.00000001,"b":0}"#,
        r#"{"a":"0","b":0}"#,
    ] {
        assert!(model.predict(invalid).is_err(), "{invalid}");
    }
    for invalid in [
        "in:x,in:x,out:y\n0,0,0",
        "in:x,out:y,out:y\n0,0,0",
        "in:text,out:y\n0,0",
        "in:x,out:y\nNaN,0",
        "in:x,out:y\n0,1.1",
        "in:x,out:y\n0,-1.00000001",
        "out:y,in:x\n0,0",
        "in:x,out:y\n0",
        "in:x,out:y\n0,0,0",
    ] {
        assert!(parse_training_csv(invalid, "signal").is_err(), "{invalid}");
    }
    let one = parse_training_csv("in:cooling,out:cooling\n0.2,0.3", "signal")?;
    assert_eq!(Network::new("signal", &one, 1)?.labels, ["cooling"]);
    let categories = parse_training_csv("in:x,label\n-1,low\n1,high", "signal-classifier")?;
    assert!(Network::new("signal-classifier", &categories, 2)?.is_signal());
    assert!(parse_training_csv("in:x,label\n-1,text\n1,high", "signal-classifier").is_err());
    assert!(parse_training_csv("in:x,label\n-1, low\n1,high", "signal-classifier").is_err());
    let mut invalid = Network::new("signal-classifier", &categories, 2)?;
    invalid.labels[1] = "text".into();
    assert!(invalid.validate().is_err());
    let replies = parse_training_csv(
        "text,response\r\n\"hello, friend\",\"Hello, friend.\"\r\n",
        "reply",
    )?;
    assert_eq!(replies[0].text, "hello, friend");
    assert_eq!(replies[0].label, "Hello, friend.");
    Ok(())
}

#[test]
fn regression_gradient_matches_independent_finite_difference() -> Result<()> {
    let rows = regression_data();
    let model = Network::new_sized("signal", &rows, 17, 64)?;
    let layout = model.layout()?;
    let width = model.width();
    let input = vec![(0, 0.31), (1, -0.47)];
    let targets = vec![0.12, -0.23];
    let forward = model.forward(&layout, &input)?;
    let (loss, deltas) = model.loss_deltas(&data::Target::Values(targets.clone()), &forward);
    let mut gradient = vec![0.0; layout.params];
    model.accumulate_logits_gradient(&layout, &input, &forward, &deltas, &mut gradient)?;
    // Independent f64 reference for the two bounded real outputs.
    let evaluate = |weights: &[f64]| -> f64 {
        let hidden: Vec<_> = (0..width)
            .map(|h| {
                (weights[2 * width + h]
                    + weights[h] * f64::from(input[0].1)
                    + weights[width + h] * f64::from(input[1].1))
                .tanh()
            })
            .collect();
        targets
            .iter()
            .enumerate()
            .map(|(i, &target)| {
                let start = 3 * width + i * width;
                let score = weights[5 * width + i]
                    + hidden
                        .iter()
                        .zip(&weights[start..start + width])
                        .map(|(h, w)| h * w)
                        .sum::<f64>();
                (score.tanh() - f64::from(target)).powi(2)
            })
            .sum::<f64>()
            / 2.0
    };
    let mut weights = model
        .weights
        .iter()
        .copied()
        .map(f64::from)
        .collect::<Vec<_>>();
    assert!((f64::from(loss) - evaluate(&weights)).abs() < 1e-6);
    let eps = 1e-5;
    for i in [
        3,
        width + 3,
        layout.hidden_bias + 3,
        layout.output_weights + 3,
        layout.output_bias + 1,
    ] {
        weights[i] += eps;
        let plus = evaluate(&weights);
        weights[i] -= 2.0 * eps;
        let minus = evaluate(&weights);
        weights[i] += eps;
        let numerical = (plus - minus) / (2.0 * eps);
        assert!(
            (f64::from(gradient[i]) - numerical).abs() < 2e-6,
            "parameter {i}"
        );
    }
    Ok(())
}

#[test]
fn sized_regression_and_classifier_learn_and_roundtrip() -> Result<()> {
    let rows = regression_data();
    let mut model = Network::new_sized("signal", &rows, 19, 64)?;
    let cfg = cfg();
    let first = model.train_epoch(&rows, &cfg)?;
    for _ in 1..cfg.epochs {
        model.train_epoch(&rows, &cfg)?;
    }
    assert!(model.loss.unwrap() < first * 0.15);
    let input = BTreeMap::from([("x".into(), 0.4), ("y".into(), -0.4)]);
    let output = model.predict_signals(&input)?;
    assert_eq!(model.labels, ["difference", "sum"]);
    assert!(
        (output[0] - 0.32).abs() < 0.16 && output[1].abs() < 0.16,
        "{output:?}"
    );
    assert!(output.iter().all(|v| (-1.0..=1.0).contains(v)));
    assert_eq!(model.params(), 2 * 64 + 64 + 2 * 64 + 2);
    let saved = serde_json::to_string(&model)?;
    let loaded: Network = serde_json::from_str(&saved)?;
    loaded.validate()?;
    assert_eq!(loaded.width(), 64);
    assert_eq!(loaded.predict_signals(&input)?, output);
    let rows = parse_training_csv(
        "in:x,label\n-0.8,low\n-0.4,low\n0.4,high\n0.8,high",
        "signal-classifier",
    )?;
    let mut classifier = Network::new_sized("signal-classifier", &rows, 2, 128)?;
    for _ in 0..20 {
        classifier.train_epoch(&rows, &cfg)?;
    }
    assert!(classifier.is_signal() && !classifier.is_regression());
    let p = classifier.predict(r#"{"x":0.6}"#)?;
    assert!(p[0] > 0.8 && (p.iter().sum::<f32>() - 1.0).abs() < 1e-6);
    Ok(())
}

#[test]
fn reply_learns_user_sequences_and_respects_limits() -> Result<()> {
    let rows = parse_training_csv(
        "text,response\nhello there,greetings friend\ngoodbye now,take care",
        "reply",
    )?;
    let mut model = Network::new_sized("reply", &rows, 23, 64)?;
    assert!(model.is_reply());
    assert_eq!(model.training_rows(&rows)?, 6);
    let cfg = cfg();
    for _ in 0..40 {
        model.train_epoch(&rows, &cfg)?;
    }
    assert_eq!(model.generate("hello there", 8)?, "greetings friend");
    assert_eq!(model.generate("goodbye now", 8)?, "take care");
    assert_eq!(model.generate("hello there", 1)?, "greetings");
    assert!(model.generate("hello there", 0).is_err());
    assert!(model.generate("hello there", 65).is_err());
    let new_token = [Sample {
        text: "hello there".into(),
        label: "unknown token".into(),
    }];
    assert!(model.validate_samples(&new_token).is_err());
    let too_many = [Sample {
        text: "hello".into(),
        label: "word ".repeat(65),
    }];
    assert!(Network::new("reply", &too_many, 1).is_err());
    let reserved = [Sample {
        text: "hello".into(),
        label: "<eos>".into(),
    }];
    assert!(Network::new("reply", &reserved, 1).is_err());
    Ok(())
}

#[test]
fn old_serialized_shape_keeps_implicit_default_width() -> Result<()> {
    let rows = parse_csv("text,label\nalpha,A\nbeta,B")?;
    let old = Network::new("word", &rows, 7)?;
    let value = serde_json::to_value(&old)?;
    assert!(value.get("width").is_none());
    assert!(value.get("input_names").is_none());
    let restored: Network = serde_json::from_value(value.clone())?;
    assert_eq!(restored.width(), 32);
    assert_eq!(serde_json::to_value(restored)?, value);
    let sized = Network::new_sized("word", &rows, 7, 256)?;
    assert_eq!(sized.params(), 256 * 256 + 256 + 2 * 256 + 2);
    let mut value = serde_json::to_value(&sized)?;
    assert_eq!(value["width"], 256);
    value["width"] = json!(33);
    assert!(
        serde_json::from_value::<Network>(value)?
            .validate()
            .is_err()
    );
    Ok(())
}

#[test]
fn architecture_estimates_and_checked_bounds() -> Result<()> {
    let rows = regression_data();
    let architecture = Architecture {
        family: Family::Dense,
        activation: Activation::Relu,
        layers: vec![512, 256],
    };
    let estimate = Network::estimate("signal", &rows, &architecture)?;
    assert_eq!(estimate.layer_sizes, [2, 512, 256, 2]);
    assert_eq!(estimate.activation_units, 768);
    assert_eq!(estimate.rows, rows.len());
    assert_eq!(
        estimate.params,
        2 * 512 + 512 + 512 * 256 + 256 + 256 * 2 + 2
    );
    assert_eq!(estimate, architecture.estimate_for(2, 2, rows.len())?);
    let model = Network::new_architecture("signal", &rows, 4, architecture.clone())?;
    assert_eq!(model.architecture(), architecture);
    assert_eq!(model.estimate_model()?.params, model.params());
    assert_eq!(model.estimate_model()?.rows, 0);
    assert_eq!(model.bytes(), model.params() * 12);
    let arbitrary = Network::new_sized("signal", &rows, 5, 513)?;
    assert_eq!(arbitrary.width(), 513);
    for (family, layers) in [
        (Family::Dense, vec![]),
        (Family::Dense, vec![0]),
        (Family::Dense, vec![MAX_WIDTH + 1]),
        (Family::Dense, vec![1; MAX_LAYERS + 1]),
        (Family::Dense, vec![MAX_WIDTH, MAX_WIDTH]),
        (Family::Residual, vec![32]),
        (Family::Residual, vec![16, 32]),
    ] {
        let invalid = Architecture {
            family,
            activation: Activation::Tanh,
            layers,
        };
        assert!(Network::estimate("signal", &rows, &invalid).is_err());
    }
    let oversized = json!({"family":"dense","activation":"tanh","layers":vec![1; MAX_LAYERS+1]});
    assert!(serde_json::from_value::<Architecture>(oversized).is_err());
    Ok(())
}

fn reference_deep_loss(
    weights: &[f64],
    input: &[f64],
    expected: &[f64],
    architecture: &Architecture,
) -> f64 {
    // Independent scalar f64 evaluation, including the identity branch.
    let mut previous = input.to_vec();
    let mut offset = 0;
    for (index, width) in architecture
        .layers
        .iter()
        .copied()
        .chain(std::iter::once(expected.len()))
        .enumerate()
    {
        let input_width = previous.len();
        let bias = offset + input_width * width;
        let hidden = index < architecture.layers.len();
        let mut output = Vec::new();
        for j in 0..width {
            let z = weights[bias + j]
                + previous
                    .iter()
                    .enumerate()
                    .map(|(i, x)| {
                        let weight = if index == 0 {
                            offset + i * width + j
                        } else {
                            offset + j * input_width + i
                        };
                        x * weights[weight]
                    })
                    .sum::<f64>();
            let mut a = if !hidden {
                z.tanh()
            } else {
                match architecture.activation {
                    Activation::Tanh => z.tanh(),
                    Activation::Relu => z.max(0.0),
                    Activation::LeakyRelu => {
                        if z > 0.0 {
                            z
                        } else {
                            0.01 * z
                        }
                    }
                }
            };
            if hidden && index > 0 && architecture.family == Family::Residual {
                a += previous[j];
            }
            output.push(a);
        }
        offset = bias + width;
        previous = output;
    }
    previous
        .iter()
        .zip(expected)
        .map(|(a, b)| (a - b).powi(2))
        .sum::<f64>()
        / expected.len() as f64
}

#[test]
fn deep_and_residual_gradient_match_all_parameter_finite_differences() -> Result<()> {
    let rows = regression_data();
    let input = vec![(0, 0.31f32), (1, -0.47f32)];
    let dense = input.iter().map(|(_, x)| f64::from(*x)).collect::<Vec<_>>();
    let targets = vec![0.12f32, -0.23];
    let expected = targets.iter().copied().map(f64::from).collect::<Vec<_>>();
    for architecture in [
        Architecture {
            family: Family::Dense,
            activation: Activation::Tanh,
            layers: vec![3, 5, 4],
        },
        Architecture {
            family: Family::Dense,
            activation: Activation::Relu,
            layers: vec![5, 3],
        },
        Architecture {
            family: Family::Residual,
            activation: Activation::LeakyRelu,
            layers: vec![4, 4, 4],
        },
    ] {
        let mut model = Network::new_architecture("signal", &rows, 21, architecture.clone())?;
        let layout = model.layout()?;
        for (i, w) in model.weights.iter_mut().enumerate() {
            *w = ((i % 7) as f32 - 3.0) * 0.07;
        }
        for layer in &layout.layers[..layout.layers.len() - 1] {
            for h in 0..layer.output {
                model.weights[layer.bias + h] = if h % 2 == 0 { 0.17 } else { -0.21 };
            }
        }
        let forward = model.forward(&layout, &input)?;
        let (loss, deltas) = model.loss_deltas(&data::Target::Values(targets.clone()), &forward);
        let mut grad = vec![0.0; layout.params];
        model.accumulate_logits_gradient(&layout, &input, &forward, &deltas, &mut grad)?;
        let mut weights = model
            .weights
            .iter()
            .copied()
            .map(f64::from)
            .collect::<Vec<_>>();
        assert!(
            (f64::from(loss) - reference_deep_loss(&weights, &dense, &expected, &architecture))
                .abs()
                < 2e-6
        );
        let eps = 1e-5;
        for index in 0..weights.len() {
            weights[index] += eps;
            let plus = reference_deep_loss(&weights, &dense, &expected, &architecture);
            weights[index] -= 2.0 * eps;
            let minus = reference_deep_loss(&weights, &dense, &expected, &architecture);
            weights[index] += eps;
            let numerical = (plus - minus) / (2.0 * eps);
            assert!(
                (f64::from(grad[index]) - numerical).abs() < 3e-5,
                "{architecture:?} parameter {index}: {} vs {numerical}",
                grad[index]
            );
        }
    }
    Ok(())
}

#[test]
fn large_packed_model_roundtrip_and_malformed_encoding() -> Result<()> {
    let rows = parse_csv("text,label\nalpha,A\nbeta,B")?;
    let model = Network::new_sized("hybrid", &rows, 8, 512)?;
    let estimate = model.estimate_model()?;
    assert!(estimate.params > super::architecture::LEGACY_PARAMS);
    let value = serde_json::to_value(&model)?;
    assert_eq!(value["version"], 2);
    assert!(value.get("width").is_none());
    assert_eq!(
        value["architecture"],
        json!({"family":"dense","activation":"tanh","layers":[512]})
    );
    for key in ["weights", "first_moment", "second_moment"] {
        assert!(value[key].as_str().unwrap().starts_with("f32le:"));
    }
    let restored: Network = serde_json::from_value(value.clone())?;
    restored.validate()?;
    assert_eq!(restored.predict("alpha")?, model.predict("alpha")?);
    assert!(
        restored
            .weights
            .iter()
            .zip(&model.weights)
            .all(|(a, b)| a.to_bits() == b.to_bits())
    );
    assert!(serde_json::to_vec(&model)?.len() <= estimate.storage_bound);
    for malformed in ["f32le:AAAA", "f32le:AADAfw==", "bad"] {
        let mut changed = value.clone();
        changed["weights"] = json!(malformed);
        assert!(serde_json::from_value::<Network>(changed).is_err());
    }
    let mut conflicting = value;
    conflicting["width"] = json!(512);
    assert!(
        serde_json::from_value::<Network>(conflicting)?
            .validate()
            .is_err()
    );
    Ok(())
}

#[test]
fn deep_training_is_reproducible_and_cancellation_rolls_back() -> Result<()> {
    use std::cell::{Cell, RefCell};
    let rows = regression_data();
    let architecture = Architecture {
        family: Family::Residual,
        activation: Activation::LeakyRelu,
        layers: vec![8, 8, 8],
    };
    let mut a = Network::new_architecture("signal", &rows, 31, architecture.clone())?;
    let mut b = Network::new_architecture("signal", &rows, 31, architecture)?;
    let cfg = cfg();
    let before = serde_json::to_vec(&a)?;
    let cancelled = Cell::new(false);
    let error = a
        .train_epoch_with_progress(
            &rows,
            &cfg,
            &Trainer::default(),
            &|| cancelled.get(),
            &|_, _, _| cancelled.set(true),
        )
        .unwrap_err();
    assert_eq!(error.to_string(), "cancelled");
    assert_eq!(serde_json::to_vec(&a)?, before);
    let observed = RefCell::new(Vec::new());
    let first = a.train_epoch_with_progress(
        &rows,
        &cfg,
        &Trainer::default(),
        &|| false,
        &|done, total, loss| observed.borrow_mut().push((done, total, loss)),
    )?;
    assert_eq!(
        observed.borrow().last().copied(),
        Some((rows.len(), rows.len(), first))
    );
    b.train_epoch(&rows, &cfg)?;
    for _ in 1..20 {
        a.train_epoch(&rows, &cfg)?;
        b.train_epoch(&rows, &cfg)?;
    }
    assert!(a.loss.unwrap() < first);
    assert_eq!(serde_json::to_vec(&a)?, serde_json::to_vec(&b)?);
    let mut restored: Network = serde_json::from_str(&serde_json::to_string(&a)?)?;
    restored.train_epoch(&rows, &cfg)?;
    a.train_epoch(&rows, &cfg)?;
    assert_eq!(serde_json::to_vec(&a)?, serde_json::to_vec(&restored)?);
    Ok(())
}
