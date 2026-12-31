// Copyright (c) 2026 me@olegfed.ru
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-HREN-Commercial

//! Bounded, lossless parameter storage. Legacy arrays retain their JSON encoding.
use super::architecture::{LEGACY_PARAMS, MAX_PARAMS};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::de::{Error as _, SeqAccess, Visitor};
use serde::ser::{Error as _, SerializeSeq};
use serde::{Deserialize, Deserializer, Serializer};
use std::fmt;
use std::marker::PhantomData;

const PREFIX: &str = "f32le:";

pub(super) fn bounded_vec<'de, D, T, const LIMIT: usize>(
    deserializer: D,
) -> Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    struct Bounded<T, const LIMIT: usize>(PhantomData<T>);
    impl<'de, T: Deserialize<'de>, const LIMIT: usize> Visitor<'de> for Bounded<T, LIMIT> {
        type Value = Vec<T>;
        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(formatter, "an array of at most {LIMIT} elements")
        }
        fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Self::Value, A::Error> {
            let hint = sequence.size_hint().unwrap_or(0);
            if hint > LIMIT {
                return Err(A::Error::custom("Array exceeds model limit"));
            }
            let mut values = Vec::new();
            values.try_reserve_exact(hint).map_err(A::Error::custom)?;
            while let Some(value) = sequence.next_element()? {
                if values.len() == LIMIT {
                    return Err(A::Error::custom("Array exceeds model limit"));
                }
                values.try_reserve(1).map_err(A::Error::custom)?;
                values.push(value);
            }
            Ok(values)
        }
    }
    deserializer.deserialize_seq(Bounded::<T, LIMIT>(PhantomData))
}

struct BoundedString<const BYTES: usize>(String);

impl<'de, const BYTES: usize> Deserialize<'de> for BoundedString<BYTES> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct Text<const BYTES: usize>;
        impl<'de, const BYTES: usize> Visitor<'de> for Text<BYTES> {
            type Value = BoundedString<BYTES>;
            fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(formatter, "a string of at most {BYTES} UTF-8 bytes")
            }
            fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
                if value.len() > BYTES {
                    return Err(E::custom("Model string exceeds length limit"));
                }
                let mut text = String::new();
                text.try_reserve_exact(value.len()).map_err(E::custom)?;
                text.push_str(value);
                Ok(BoundedString(text))
            }
            fn visit_string<E: serde::de::Error>(self, value: String) -> Result<Self::Value, E> {
                if value.len() > BYTES {
                    return Err(E::custom("Model string exceeds length limit"));
                }
                Ok(BoundedString(value))
            }
        }
        deserializer.deserialize_string(Text::<BYTES>)
    }
}

pub(super) fn deserialize_labels<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<String>, D::Error> {
    let strings =
        bounded_vec::<D, BoundedString<{ super::MAX_LABEL }>, { super::MAX_LABELS }>(deserializer)?;
    Ok(strings.into_iter().map(|text| text.0).collect())
}

pub(super) fn deserialize_input_names<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<String>, D::Error> {
    let strings =
        bounded_vec::<D, BoundedString<64>, { super::data::MAX_SIGNAL_FIELDS }>(deserializer)?;
    Ok(strings.into_iter().map(|text| text.0).collect())
}

pub(super) fn serialize<S: Serializer>(values: &[f32], serializer: S) -> Result<S::Ok, S::Error> {
    if values.len() > MAX_PARAMS {
        return Err(S::Error::custom("Parameter vector exceeds model limit"));
    }
    if values.len() <= LEGACY_PARAMS {
        let mut sequence = serializer.serialize_seq(Some(values.len()))?;
        for value in values {
            sequence.serialize_element(value)?;
        }
        return sequence.end();
    }
    let bytes = values
        .len()
        .checked_mul(4)
        .ok_or_else(|| S::Error::custom("Parameter byte count overflow"))?;
    let encoded_len = bytes
        .div_ceil(3)
        .checked_mul(4)
        .ok_or_else(|| S::Error::custom("Parameter encoding size overflow"))?;
    let mut raw = Vec::new();
    raw.try_reserve_exact(bytes).map_err(S::Error::custom)?;
    for &value in values {
        raw.extend_from_slice(&value.to_le_bytes());
    }
    let total = PREFIX
        .len()
        .checked_add(encoded_len)
        .ok_or_else(|| S::Error::custom("Parameter encoding size overflow"))?;
    let mut encoded = Vec::new();
    encoded.try_reserve_exact(total).map_err(S::Error::custom)?;
    encoded.extend_from_slice(PREFIX.as_bytes());
    encoded.resize(total, 0);
    let written = STANDARD
        .encode_slice(&raw, &mut encoded[PREFIX.len()..])
        .map_err(S::Error::custom)?;
    encoded.truncate(PREFIX.len() + written);
    let text = String::from_utf8(encoded).map_err(S::Error::custom)?;
    serializer.serialize_str(&text)
}

pub(super) fn deserialize<'de, D: Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<f32>, D::Error> {
    struct Parameters;

    impl<'de> Visitor<'de> for Parameters {
        type Value = Vec<f32>;

        fn expecting(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("a bounded parameter array or f32le base64 string")
        }

        fn visit_seq<A: SeqAccess<'de>>(self, mut sequence: A) -> Result<Self::Value, A::Error> {
            let hint = sequence.size_hint().unwrap_or(0);
            if hint > LEGACY_PARAMS {
                return Err(A::Error::custom("Oversized legacy parameter array"));
            }
            let mut values = Vec::new();
            values.try_reserve_exact(hint).map_err(A::Error::custom)?;
            while let Some(value) = sequence.next_element::<f32>()? {
                if values.len() >= LEGACY_PARAMS {
                    return Err(A::Error::custom("Oversized legacy parameter array"));
                }
                values.try_reserve(1).map_err(A::Error::custom)?;
                values.push(value);
            }
            Ok(values)
        }

        fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Self::Value, E> {
            let encoded = value
                .strip_prefix(PREFIX)
                .ok_or_else(|| E::custom("Unknown parameter encoding"))?;
            let maximum = (MAX_PARAMS * 4).div_ceil(3) * 4;
            if encoded.len() > maximum || !encoded.len().is_multiple_of(4) {
                return Err(E::custom("Invalid packed parameter length"));
            }
            // This estimate includes at most two padding bytes.
            let capacity = encoded.len() / 4 * 3;
            let mut raw = Vec::new();
            raw.try_reserve_exact(capacity).map_err(E::custom)?;
            raw.resize(capacity, 0);
            let written = STANDARD
                .decode_slice(encoded, &mut raw)
                .map_err(E::custom)?;
            if !written.is_multiple_of(4) || written / 4 > MAX_PARAMS {
                return Err(E::custom("Invalid packed parameter length"));
            }
            let mut values = Vec::new();
            values.try_reserve_exact(written / 4).map_err(E::custom)?;
            for &chunk in raw[..written].as_chunks::<4>().0 {
                let value = f32::from_le_bytes(chunk);
                if !value.is_finite() {
                    return Err(E::custom("Nonfinite packed parameter"));
                }
                values.push(value);
            }
            Ok(values)
        }
    }

    deserializer.deserialize_any(Parameters)
}
