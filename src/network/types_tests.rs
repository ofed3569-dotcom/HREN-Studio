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
    let forward = model.forward(&layout, &input);
    let (loss, deltas) = model.loss_deltas(&data::Target::Values(targets.clone()), &forward);
    let mut gradient = vec![0.0; layout.params];
    model.accumulate_logits_gradient(&layout, &input, &forward, &deltas, &mut gradient);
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
