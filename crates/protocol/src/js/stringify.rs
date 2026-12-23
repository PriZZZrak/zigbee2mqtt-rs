//! zigbee2mqtt's `stringify` (`lib/util/stringify.ts`), with which zigbee2mqtt publishes almost
//! every payload: `JSON.stringify` with the keys of every object sorted.

use std::borrow::Cow;
use std::cmp::Ordering;

use serde::de::{Deserialize, Deserializer, MapAccess, Visitor};
use serde_json::value::RawValue;
use serde_json::{Number, Value as Json};

use super::number_to_string;

/// The payload as zigbee2mqtt's `stringify` writes it: keys sorted as JavaScript compares
/// strings (by UTF-16 code unit, so `"10"` before `"2"`), numbers as `Number#toString` writes
/// them (`10`, not `10.0`), strings escaped as `JSON.stringify` escapes them.
pub fn stable_stringify(v: &Json) -> String {
    let mut out = String::new();
    write(&mut out, v, true);
    out
}

/// `JSON.stringify(value)`: like [`stable_stringify`], the keys in their order.
pub fn stringify(v: &Json) -> String {
    let mut out = String::new();
    write(&mut out, v, false);
    out
}

fn write(out: &mut String, v: &Json, sorted: bool) {
    match v {
        Json::Null => out.push_str("null"),
        Json::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Json::Number(n) => write_number(out, n),
        Json::String(s) => write_str(out, s),
        Json::Array(items) => {
            out.push('[');
            for (i, item) in items.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write(out, item, sorted);
            }
            out.push(']');
        }
        Json::Object(m) => {
            let mut entries: Vec<_> = m.iter().collect();
            if sorted {
                entries.sort_by(|a, b| js_cmp(a.0, b.0));
            }
            out.push('{');
            for (i, (key, value)) in entries.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_str(out, key);
                out.push(':');
                write(out, value, sorted);
            }
            out.push('}');
        }
    }
}

fn write_number(out: &mut String, n: &Number) {
    match (n.as_i64(), n.as_u64()) {
        (Some(i), _) => out.push_str(&i.to_string()),
        (_, Some(u)) => out.push_str(&u.to_string()),
        _ => match n.as_f64().filter(|f| f.is_finite()) {
            Some(f) => out.push_str(&number_to_string(f)),
            None => out.push_str("null"),
        },
    }
}

/// [`stable_stringify`] of the JSON document `text` (`None` when it isn't one), read one
/// level at a time: no tree of the document is built, which for a large payload
/// (`bridge/definitions`, ~250 kB) is ten times its size.
pub fn stable_stringify_str(text: &str) -> Option<String> {
    let value: &RawValue = serde_json::from_str(text).ok()?;
    let mut out = String::with_capacity(text.len());
    write_raw(&mut out, value).ok()?;
    Some(out)
}

/// Writes `value` as [`write`] writes it parsed (sorted).
fn write_raw(out: &mut String, value: &RawValue) -> serde_json::Result<()> {
    let text = value.get();
    match text.as_bytes().first() {
        Some(b'{') => {
            let Entries(mut entries) = serde_json::from_str(text)?;
            // a key given twice keeps its last value (`Map::insert`); the sort is stable
            entries.sort_by(|a, b| js_cmp(&a.0, &b.0));
            let last = |i: usize| entries.get(i + 1).is_none_or(|n| n.0 != entries[i].0);
            let kept: Vec<usize> = (0..entries.len()).filter(|i| last(*i)).collect();
            out.push('{');
            for (n, i) in kept.into_iter().enumerate() {
                if n > 0 {
                    out.push(',');
                }
                let (key, value) = &entries[i];
                write_str(out, key);
                out.push(':');
                write_raw(out, value)?;
            }
            out.push('}');
        }
        Some(b'[') => {
            let items: Vec<&RawValue> = serde_json::from_str(text)?;
            out.push('[');
            for (i, item) in items.into_iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write_raw(out, item)?;
            }
            out.push(']');
        }
        Some(b'"') => write_str(out, &serde_json::from_str::<Text>(text)?.0),
        Some(b't' | b'f' | b'n') => out.push_str(text),
        _ => write_number(out, &serde_json::from_str(text)?),
    }
    Ok(())
}

/// A JSON string, borrowed from the document unless it has escapes.
struct Text<'a>(Cow<'a, str>);

impl<'de> Deserialize<'de> for Text<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Text<'de>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a string")
            }
            fn visit_borrowed_str<E>(self, s: &'de str) -> Result<Self::Value, E> {
                Ok(Text(Cow::Borrowed(s)))
            }
            fn visit_str<E>(self, s: &str) -> Result<Self::Value, E> {
                Ok(Text(Cow::Owned(s.to_owned())))
            }
        }
        deserializer.deserialize_str(V)
    }
}

/// The entries of a JSON object in the document's order, duplicates included.
struct Entries<'a>(Vec<(Cow<'a, str>, &'a RawValue)>);

impl<'de> Deserialize<'de> for Entries<'de> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Entries<'de>;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("an object")
            }
            fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Self::Value, A::Error> {
                let mut entries = Vec::with_capacity(map.size_hint().unwrap_or(0));
                while let Some((Text(key), value)) = map.next_entry::<Text, &RawValue>()? {
                    entries.push((key, value));
                }
                Ok(Entries(entries))
            }
        }
        deserializer.deserialize_map(V)
    }
}

/// `JSON.stringify` of a string; serde_json escapes the same characters (`"`, `\`, control
/// characters, with `\b \t \n \f \r` and lower case `\u00xx`).
fn write_str(out: &mut String, s: &str) {
    out.push_str(&Json::from(s).to_string());
}

/// JavaScript's `<` on strings: by UTF-16 code unit.
fn js_cmp(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn sorts_keys_like_zigbee2mqtt() {
        let v = json!({"b": 1.0, "a": [1.5, "x\"", {"d": null, "c": true}]});
        assert_eq!(
            stable_stringify(&v),
            r#"{"a":[1.5,"x\"",{"c":true,"d":null}],"b":1}"#
        );
        assert_eq!(stable_stringify(&json!("ON")), r#""ON""#);
        assert_eq!(
            stringify(&v),
            r#"{"b":1,"a":[1.5,"x\"",{"d":null,"c":true}]}"#
        );
    }

    /// The document read as text is written as its parsed value is, the cases where parsing
    /// changes the text included (escapes, numbers, a key given twice, whitespace).
    #[test]
    fn text_is_written_like_its_value() {
        let documents = [
            r#"{"b": 1.0, "a": [1.5, "x\"", {"d": null, "c": true}]}"#,
            r#"{"2":"b","10":"a","1":[],"":{},"B":1,"a":2,"é":3,"😀":4,"｡":5}"#,
            r#"{"t":"tab\tnl\nctl\u0001q\"bs\\","u":"\u00e9\/\ud83d\ude00","n":[0.1,-0.0,1e21,1.5e-7,123456789012,-5,18446744073709551615,123456789012345678901234,1E2,-1.25e-300]}"#,
            r#"{"k":1,"j":2,"k":{"z":3,"z":[4]}}"#,
            r#"{"\u0061":1,"a\u0000":2}"#,
            " [ {\n\"x\" : [ ] , \"w\":{ } } , true , false , null , \"\" ] ",
            "[]",
            "{}",
        ];
        for text in documents {
            let value: Json = serde_json::from_str(text).unwrap();
            assert_eq!(
                stable_stringify_str(text),
                Some(stable_stringify(&value)),
                "{text}"
            );
        }
        // the large documents zigbee2mqtt-rs publishes
        let table = include_str!("../zcl/herdsman_clusters.json");
        let value: Json = serde_json::from_str(table).unwrap();
        assert_eq!(stable_stringify_str(table), Some(stable_stringify(&value)));
        for invalid in ["", "{", r#"{"a":}"#, "[1,]", "[1] x", "ON", r#""\ud800""#] {
            assert_eq!(
                stable_stringify_str(invalid),
                serde_json::from_str::<Json>(invalid)
                    .ok()
                    .map(|v| stable_stringify(&v)),
                "{invalid}"
            );
        }
    }

    /// zigbee2mqtt's `stringify` on the same values (node, zigbee2mqtt 2.14.3).
    #[test]
    fn matches_zigbee2mqtt_output() {
        let v = json!({"2": "b", "10": "a", "1": [], "": {}, "B": 1, "a": 2, "é": 3, "\u{1F600}": 4, "\u{FF61}": 5});
        assert_eq!(
            stable_stringify(&v),
            r#"{"":{},"1":[],"10":"a","2":"b","B":1,"a":2,"é":3,"😀":4,"｡":5}"#
        );
        let v = json!({"t": "tab\tnl\nctl\u{1}q\"bs\\", "n": [0.1, -0.0, 1e21, 1.5e-7, 123456789012u64]});
        assert_eq!(
            stable_stringify(&v),
            r#"{"n":[0.1,0,1e+21,1.5e-7,123456789012],"t":"tab\tnl\nctl\u0001q\"bs\\"}"#
        );
    }
}
