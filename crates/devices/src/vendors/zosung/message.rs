//! The message of a code to send ([`normalize`]) and the timings of a learned one ([`timings`]).

use anyhow::{Result, anyhow, bail};
use protocol::js::{self, buffer, number_json};
use serde_json::{Map, Value as Json, json};

/// `normalizeIrMsg`: the JSON message the blaster takes, from a `/set` value: timings
/// (`{timings, modulation, repeat_count}`), a code with its parameters (`{key_code, ..}`), a whole
/// message, or a bare code (base64, as learned). The keys keep the order herdsman sends them in.
pub(super) fn normalize(value: &Json) -> Result<String> {
    if let Json::Object(object) = value
        && object.contains_key("timings")
    {
        return Ok(of_object(object)?.unwrap_or_else(|| js::stringify(value)));
    }
    let text = match value {
        Json::Null => String::new(),
        other => js::string(other),
    };
    let trimmed = text.trim();
    if trimmed.is_empty() {
        bail!("IR code payload is empty");
    }
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        let parsed = serde_json::from_str::<Map<String, Json>>(trimmed).map_err(Into::into);
        match parsed.and_then(|object| of_object(&object)) {
            Ok(Some(message)) => return Ok(message),
            Ok(None) => {}
            Err(e) => tracing::debug!("JSON parse failed, treating as captured key_code: {e}"),
        }
    }
    Ok(message(
        &json!(300),
        &json!(1),
        &json!(38000),
        &json!(1),
        &json!(trimmed),
    ))
}

/// The message of an object with timings, of a whole message or of a code with its parameters.
fn of_object(object: &Map<String, Json>) -> Result<Option<String>> {
    if object.get("timings").is_some_and(Json::is_array) {
        return of_timings(object).map(Some);
    }
    if object.contains_key("key_num") && object.contains_key("key1") {
        return Ok(Some(js::stringify(&Json::Object(object.clone()))));
    }
    Ok(object.get("key_code").map(|code| {
        message(
            &or(object, "delay", 300),
            &or(object, "num", 1),
            &or(object, "freq", 38000),
            &or(object, "type", 1),
            code,
        )
    }))
}

/// JavaScript's `object.key ?? default`
fn or(object: &Map<String, Json>, key: &str, default: u32) -> Json {
    match object.get(key) {
        None | Some(Json::Null) => json!(default),
        Some(v) => v.clone(),
    }
}

fn message(delay: &Json, num: &Json, freq: &Json, kind: &Json, code: &Json) -> String {
    js::stringify(&json!({
        "key_num": 1,
        "delay": delay,
        "key1": {"num": num, "freq": freq, "type": kind, "key_code": code},
    }))
}

/// `buildIrMsgFromTimings`
fn of_timings(object: &Map<String, Json>) -> Result<String> {
    let timings = object
        .get("timings")
        .and_then(Json::as_array)
        .filter(|t| !t.is_empty())
        .ok_or_else(|| anyhow!("timings must be a non-empty array"))?;
    let modulation = or(object, "modulation", 38000);
    if !modulation.as_f64().is_some_and(|m| m > 30000.0) {
        bail!("Invalid modulation frequency");
    }
    let num = match or(object, "repeat_count", 0) {
        // `1 + "2"` is a string in JavaScript
        Json::String(s) => json!(format!("1{s}")),
        count => number_json(1.0 + js::number(&count)),
    };
    let code = json!(encode_timings(timings)?);
    Ok(message(&json!(300), &num, &modulation, &json!(1), &code))
}

/// `encodeTuyaTimings`: the durations as 16 bit little-endian values in Tuya's compressed format,
/// in literal blocks only, as base64.
fn encode_timings(timings: &[Json]) -> Result<String> {
    let mut raw = Vec::with_capacity(timings.len() * 2);
    for (i, timing) in timings.iter().enumerate() {
        let v = js::number(timing).trunc().abs();
        if !v.is_finite() || v > 65535.0 {
            bail!("Invalid timing at index {i}: {}", js::string(timing));
        }
        #[expect(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "an integer between 0 and 65535"
        )]
        raw.extend((v as u16).to_le_bytes());
    }
    let mut compressed = Vec::with_capacity(raw.len() + raw.len() / 32 + 1);
    for block in raw.chunks(32) {
        compressed.push(u8::try_from(block.len() - 1).expect("at most 32 bytes"));
        compressed.extend_from_slice(block);
    }
    Ok(buffer::base64(&compressed))
}

/// `decodeTuyaTimings`: the durations of a learned code, pulses positive and pauses negative. A
/// truncated or malformed code gives those decoded before the fault.
pub(super) fn timings(code: &[u8]) -> Vec<i32> {
    let mut raw = vec![];
    // `None` at the fault; what was decoded stays in `raw`
    let _ = decompress(code, &mut raw);
    let (values, _) = raw.as_chunks::<2>();
    values
        .iter()
        .enumerate()
        .map(|(i, b)| {
            let v = i32::from(u16::from_le_bytes(*b));
            if i % 2 == 0 { v } else { -v }
        })
        .collect()
}

/// Longest output: a learned code has at most some hundred timings; a short malformed one could
/// expand without end.
const MAX_DECOMPRESSED: usize = 0x10000;

/// Tuya's compressed format: literal blocks, and references to earlier output.
fn decompress(code: &[u8], out: &mut Vec<u8>) -> Option<()> {
    let mut bytes = code.iter().copied();
    while let Some(header) = bytes.next() {
        let low = header & 0x1f;
        match header >> 5 {
            0 => {
                for _ in 0..=low {
                    out.push(bytes.next()?);
                }
            }
            kind => {
                let mut length = usize::from(kind) + 2;
                if kind == 7 {
                    // 255 for every 0xff, then the rest
                    loop {
                        let more = bytes.next()?;
                        length += usize::from(more);
                        if more != 0xff {
                            break;
                        }
                    }
                }
                let offset = usize::from(u16::from_be_bytes([low, bytes.next()?])) + 1;
                for _ in 0..length {
                    out.push(*out.get(out.len().checked_sub(offset)?)?);
                }
            }
        }
        if out.len() > MAX_DECOMPRESSED {
            return None;
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// herdsman-converters 26.139.0's messages for the same `/set` values.
    #[test]
    fn messages_are_herdsmans() {
        let wrapped = |num: &str, freq: u32, code: &str| {
            format!(
                r#"{{"key_num":1,"delay":300,"key1":{{"num":{num},"freq":{freq},"type":1,"key_code":{}}}}}"#,
                json!(code)
            )
        };
        let twenty: Vec<u32> = (1..=20).collect();
        let cases = [
            (json!("AAECAw== "), wrapped("1", 38000, "AAECAw==")),
            (
                json!({"timings": [9000, -4500, 560, "-560"]}),
                wrapped("1", 38000, "BygjlBEwAjAC"),
            ),
            (
                json!({"timings": twenty, "modulation": 40000, "repeat_count": 2}),
                wrapped(
                    "3",
                    40000,
                    "HwEAAgADAAQABQAGAAcACAAJAAoACwAMAA0ADgAPABAABxEAEgATABQA",
                ),
            ),
            (
                json!({"timings": [100], "repeat_count": "2"}),
                wrapped(r#""12""#, 38000, "AWQA"),
            ),
            (
                json!({"timings": null, "key_num": 1, "key1": {"key_code": "B", "num": 1.0}}),
                r#"{"timings":null,"key_num":1,"key1":{"key_code":"B","num":1}}"#.into(),
            ),
            (
                json!({"timings": 0, "key_code": "C", "delay": null, "freq": 36000}),
                wrapped("1", 36000, "C"),
            ),
            (
                json!({"timings": 0, "b": 1, "a": 2}),
                r#"{"timings":0,"b":1,"a":2}"#.into(),
            ),
            // only an object with timings is looked into
            (
                json!({"key_code": "D"}),
                wrapped("1", 38000, "[object Object]"),
            ),
            (
                json!(r#"{"key_code":"E","type":0}"#),
                wrapped("1", 38000, "E").replace(r#""type":1"#, r#""type":0"#),
            ),
            (
                json!(r#"{"key1":{"z":1},"key_num":1}"#),
                r#"{"key1":{"z":1},"key_num":1}"#.into(),
            ),
            (
                json!(r#"{"timings":[5,6],"modulation":56000}"#),
                wrapped("1", 56000, "AwUABgA="),
            ),
            (
                json!(r#"{"timings":[]}"#),
                wrapped("1", 38000, r#"{"timings":[]}"#),
            ),
            (json!("{broken}"), wrapped("1", 38000, "{broken}")),
            (json!(42), wrapped("1", 38000, "42")),
            (json!(["a", 1]), wrapped("1", 38000, "a,1")),
        ];
        for (value, expected) in cases {
            assert_eq!(normalize(&value).unwrap(), expected, "{value}");
        }
    }

    #[test]
    fn invalid_codes_have_herdsmans_errors() {
        for (value, error) in [
            (json!(null), "IR code payload is empty"),
            (json!(""), "IR code payload is empty"),
            (json!("  "), "IR code payload is empty"),
            (json!([]), "IR code payload is empty"),
            (json!({"timings": []}), "timings must be a non-empty array"),
            (
                json!({"timings": [1], "modulation": "38000"}),
                "Invalid modulation frequency",
            ),
            (
                json!({"timings": [70000]}),
                "Invalid timing at index 0: 70000",
            ),
            (json!({"timings": ["x"]}), "Invalid timing at index 0: x"),
        ] {
            assert_eq!(normalize(&value).unwrap_err().to_string(), error);
        }
    }

    #[test]
    fn learned_timings_are_decompressed() {
        let code = [3, 0x28, 0x23, 0x94, 0x11, 0x20, 3, 1, 1, 2];
        assert_eq!(timings(&code), [9000, -4500, 9000, -404]);
        // an extended length: 7 + 2 + 255 + 2 bytes
        let repeated = timings(&[1, 5, 0, 0xe0, 0xff, 2, 1]);
        assert_eq!(repeated.len(), 134);
        assert_eq!(repeated[132..], [5, -5]);
        // truncated and malformed codes
        assert_eq!(timings(&[1, 5, 0, 0xe0, 5]), [5]);
        assert_eq!(timings(&[1, 9, 0, 0x3f, 0xff]), [9]);
        assert!(timings(&[5, 1]).is_empty());
        assert!(timings(&[]).is_empty());
    }
}
