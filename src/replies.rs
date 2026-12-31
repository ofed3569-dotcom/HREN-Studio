// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! A small, local, word-level autoregressive reply model for the help desk example.

use crate::network::{Config, Network, Sample};
use anyhow::{Result, bail, ensure};
use std::{collections::BTreeSet, mem::size_of};

const EOS: &str = "<eos>";
const MAX_QUESTION_BYTES: usize = 16 * 1024;
const MAX_WORDS: usize = 16;
const MAX_EPOCHS: usize = 96;
const SEED: u64 = 0x5245_504c_5901;

#[derive(Clone, Copy)]
enum Topic {
    Billing,
    Returns,
    Delivery,
}

impl Topic {
    fn parse(class: &str) -> Result<Self> {
        match class {
            "Billing" => Ok(Self::Billing),
            "Returns" => Ok(Self::Returns),
            "Delivery" => Ok(Self::Delivery),
            _ => bail!("Unsupported reply class"),
        }
    }

    fn key(self) -> &'static str {
        match self {
            Self::Billing => "billing",
            Self::Returns => "returns",
            Self::Delivery => "delivery",
        }
    }

    fn index(self, ru: bool) -> usize {
        let topic = match self {
            Self::Billing => 0,
            Self::Returns => 1,
            Self::Delivery => 2,
        };
        2 * topic + ru as usize
    }

    // Only the small set of issue cues represented in the local corpus is used.
    fn specific(self, question: &str) -> bool {
        let lower = question.to_lowercase();
        let cues: &[&str] = match self {
            Self::Billing => &["invoice", "счёт", "счет", "счёта", "счета"],
            Self::Returns => &["refund", "деньг", "денег", "средств"],
            Self::Delivery => &["track", "отслеж", "отслед", "трек"],
        };
        cues.iter().any(|&cue| lower.contains(cue))
    }
}

struct Example {
    topic: Topic,
    ru: bool,
    question: &'static str,
    answer: &'static str,
}

// Independently written help desk examples. Answers contain no order-specific
// facts and use the same restricted vocabulary available to the decoder.
const CORPUS: &[Example] = &[
    Example {
        topic: Topic::Billing,
        ru: false,
        question: "Can I check my payment?",
        answer: "review the payment details on your receipt",
    },
    Example {
        topic: Topic::Billing,
        ru: false,
        question: "Where can I see my invoice?",
        answer: "review the invoice details in your order",
    },
    Example {
        topic: Topic::Returns,
        ru: false,
        question: "Can I return this?",
        answer: "check the return policy for your item",
    },
    Example {
        topic: Topic::Returns,
        ru: false,
        question: "How do I request a refund?",
        answer: "check the refund policy for your item",
    },
    Example {
        topic: Topic::Delivery,
        ru: false,
        question: "When will the parcel arrive?",
        answer: "check the delivery status in your order",
    },
    Example {
        topic: Topic::Delivery,
        ru: false,
        question: "How can I track the parcel?",
        answer: "check the tracking number in your order",
    },
    Example {
        topic: Topic::Billing,
        ru: true,
        question: "Как проверить оплату?",
        answer: "проверьте данные оплаты в квитанции",
    },
    Example {
        topic: Topic::Billing,
        ru: true,
        question: "Где посмотреть счёт?",
        answer: "проверьте данные счёта в заказе",
    },
    Example {
        topic: Topic::Returns,
        ru: true,
        question: "Как вернуть товар?",
        answer: "проверьте условия возврата товара",
    },
    Example {
        topic: Topic::Returns,
        ru: true,
        question: "Когда вернут деньги?",
        answer: "проверьте условия возврата средств",
    },
    Example {
        topic: Topic::Delivery,
        ru: true,
        question: "Когда доставят посылку?",
        answer: "проверьте статус доставки в заказе",
    },
    Example {
        topic: Topic::Delivery,
        ru: true,
        question: "Как отследить посылку?",
        answer: "проверьте номер отслеживания в заказе",
    },
];

fn context(topic: Topic, specific: bool, ru: bool, history: &[&str]) -> String {
    let lang = if ru { "ru" } else { "en" };
    let cue = if specific { "detail" } else { "general" };
    let class = topic.key();
    let previous = history.last().copied().unwrap_or("begin");
    let preceding = history.iter().rev().nth(1).copied().unwrap_or("begin");
    format!(
        "lang{lang} class{class} cue{cue} task{lang}{class}{cue} step{} prevone{previous} prevtwo{preceding}",
        history.len()
    )
}

fn sentence(words: &[&str]) -> String {
    let mut result = words.join(" ");
    if let Some(first) = result.chars().next() {
        let capital: String = first.to_uppercase().collect();
        result.replace_range(..first.len_utf8(), &capital);
    }
    result.push('.');
    result
}

fn decode<'a>(mut next: impl FnMut(&[&'a str]) -> Result<&'a str>) -> Result<String> {
    let mut history = Vec::new();
    loop {
        let word = next(&history)?;
        if word == EOS {
            ensure!(!history.is_empty(), "Reply ended without words");
            return Ok(sentence(&history));
        }
        ensure!(
            history.len() < MAX_WORDS,
            "Reply did not reach its end token"
        );
        history.push(word);
    }
}

/// A trained next-word model with a closed vocabulary of help desk responses.
pub struct ReplyModel {
    network: Network,
    allowed: [Vec<usize>; 6],
}

impl ReplyModel {
    /// Train reproducibly on the built-in response corpus.
    pub fn train() -> Result<Self> {
        let mut rows = Vec::new();
        let mut vocabulary: [BTreeSet<&str>; 6] = std::array::from_fn(|_| BTreeSet::new());
        for example in CORPUS {
            let words: Vec<_> = example.answer.split_whitespace().collect();
            let specific = example.topic.specific(example.question);
            let tokens = &mut vocabulary[example.topic.index(example.ru)];
            for (position, word) in words
                .iter()
                .copied()
                .chain(std::iter::once(EOS))
                .enumerate()
            {
                rows.push(Sample {
                    text: context(example.topic, specific, example.ru, &words[..position]),
                    label: word.into(),
                });
                tokens.insert(word);
            }
        }
        let network = Network::new("word", &rows, SEED)?;
        let allowed = std::array::from_fn(|slot| {
            network
                .labels
                .iter()
                .enumerate()
                .filter(|(_, token)| vocabulary[slot].contains(token.as_str()))
                .map(|(index, _)| index)
                .collect()
        });
        let mut model = Self { network, allowed };
        let config = Config {
            epochs: MAX_EPOCHS,
            batch: 8,
            rate: 0.02,
            optimizer: "adam".into(),
            accumulation: 1,
            checkpoint: 0,
        };
        for epoch in 1..=MAX_EPOCHS {
            model.network.train_epoch(&rows, &config)?;
            // Verify all complete autoregressive paths at bounded intervals.
            if epoch.is_multiple_of(8) && model.matches_corpus() {
                return Ok(model);
            }
        }
        bail!("Local reply model did not learn its example responses")
    }

    /// Generate a short response one word at a time until the end token.
    pub fn generate(&self, class: &str, question: &str, ru: bool) -> Result<String> {
        let topic = Topic::parse(class)?;
        self.generate_for(topic, question, ru)
    }

    fn generate_for(&self, topic: Topic, question: &str, ru: bool) -> Result<String> {
        ensure!(
            question.len() <= MAX_QUESTION_BYTES && !question.trim().is_empty(),
            "Reply question must be nonempty and at most {MAX_QUESTION_BYTES} UTF-8 bytes"
        );
        let specific = topic.specific(question);
        let allowed = &self.allowed[topic.index(ru)];
        decode(|history| {
            let probabilities = self
                .network
                .predict(&context(topic, specific, ru, history))?;
            let next = allowed
                .iter()
                .copied()
                .max_by(|&a, &b| probabilities[a].total_cmp(&probabilities[b]))
                .ok_or_else(|| anyhow::anyhow!("Reply vocabulary is empty"))?;
            Ok(self.network.labels[next].as_str())
        })
    }

    fn matches_corpus(&self) -> bool {
        CORPUS.iter().all(|example| {
            let expected = sentence(&example.answer.split_whitespace().collect::<Vec<_>>());
            self.generate_for(example.topic, example.question, example.ru)
                .is_ok_and(|generated| generated == expected)
        })
    }

    pub fn params(&self) -> usize {
        self.network.params()
    }

    pub fn bytes(&self) -> usize {
        self.network.bytes() + self.allowed.iter().map(Vec::len).sum::<usize>() * size_of::<usize>()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::OnceLock;

    fn model() -> &'static ReplyModel {
        static MODEL: OnceLock<ReplyModel> = OnceLock::new();
        MODEL.get_or_init(|| ReplyModel::train().unwrap())
    }

    #[test]
    fn generates_both_languages_and_responds_to_question_cues() {
        let model = model();
        for (class, ru, general, specific, expected_general, expected_specific) in [
            (
                "Billing",
                false,
                "I have a payment issue",
                "I need an invoice",
                "Review the payment details on your receipt.",
                "Review the invoice details in your order.",
            ),
            (
                "Returns",
                false,
                "I want to return an item",
                "I need a refund",
                "Check the return policy for your item.",
                "Check the refund policy for your item.",
            ),
            (
                "Delivery",
                false,
                "My parcel is late",
                "I need tracking information",
                "Check the delivery status in your order.",
                "Check the tracking number in your order.",
            ),
            (
                "Billing",
                true,
                "Не получается оплатить",
                "Нужен счет",
                "Проверьте данные оплаты в квитанции.",
                "Проверьте данные счёта в заказе.",
            ),
            (
                "Returns",
                true,
                "Хочу вернуть товар",
                "Когда будет возврат средств?",
                "Проверьте условия возврата товара.",
                "Проверьте условия возврата средств.",
            ),
            (
                "Delivery",
                true,
                "Посылка задерживается",
                "Где трек-номер?",
                "Проверьте статус доставки в заказе.",
                "Проверьте номер отслеживания в заказе.",
            ),
        ] {
            let a = model.generate(class, general, ru).unwrap();
            let b = model.generate(class, specific, ru).unwrap();
            assert_eq!(a, expected_general);
            assert_eq!(b, expected_specific);
            assert_ne!(a, b);
            assert!(a.ends_with('.') && b.ends_with('.'));
            assert!(a.split_whitespace().count() <= MAX_WORDS);
            assert!(b.split_whitespace().count() <= MAX_WORDS);
        }
        assert!(model.params() > 0 && model.bytes() >= model.params() * 4);
    }

    #[test]
    fn bounded_decoder_uses_history_and_requires_end_token() {
        let response = decode(|history| {
            Ok(match history {
                [] => "first",
                ["first"] => "second",
                ["first", "second"] => EOS,
                _ => unreachable!(),
            })
        })
        .unwrap();
        assert_eq!(response, "First second.");
        assert!(decode(|_| Ok(EOS)).is_err());
        let mut calls = 0;
        assert!(
            decode(|_| {
                calls += 1;
                Ok("loop")
            })
            .is_err()
        );
        assert_eq!(calls, MAX_WORDS + 1);
    }

    #[test]
    fn rejects_invalid_requests_and_keeps_generation_deterministic() {
        let model = model();
        assert!(model.generate("Unknown", "Question", false).is_err());
        assert!(model.generate("Billing", "", false).is_err());
        assert!(
            model
                .generate("Billing", &"a".repeat(MAX_QUESTION_BYTES + 1), false)
                .is_err()
        );
        let q = "a".repeat(MAX_QUESTION_BYTES);
        let first = model.generate("Billing", &q, false).unwrap();
        assert_eq!(first, model.generate("Billing", &q, false).unwrap());
    }
}
