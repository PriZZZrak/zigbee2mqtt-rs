//! herdsman's restrictions of attribute values and command parameters (`processRestrictions`)
//! and its checks of an attribute before it is written or read (`processAttributeWrite`,
//! `processAttributePreRead`).

use std::borrow::Cow;

use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

use super::status::status_name;
use super::types::dt;
use crate::js;

const NOT_AUTHORIZED: u8 = 0x7e;
const INVALID_VALUE: u8 = 0x87;

/// herdsman's `Restrictions` of a value: its [`Bounds`]. Most attributes and command parameters
/// have none, so they are boxed: no restriction takes a pointer instead of the ~180 bytes of
/// the bounds (herdsman's table has ~2,500 attributes and parameters). Written and read as the
/// bounds' fields (`#[serde(flatten)]` in a parent).
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Restrictions(Option<Box<Bounds>>);

/// No bounds: what [`Restrictions`] without any reads as.
static UNRESTRICTED: Bounds = Bounds {
    min: None,
    max: None,
    min_excl: None,
    max_excl: None,
    length: None,
    min_len: None,
    max_len: None,
    special: None,
};

impl Restrictions {
    pub(crate) fn new(bounds: Bounds) -> Self {
        Self((bounds != UNRESTRICTED).then(|| Box::new(bounds)))
    }
}

impl std::ops::Deref for Restrictions {
    type Target = Bounds;

    fn deref(&self) -> &Bounds {
        self.0.as_deref().unwrap_or(&UNRESTRICTED)
    }
}

impl Serialize for Restrictions {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        (**self).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Restrictions {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Bounds::deserialize(deserializer).map(Self::new)
    }
}

/// The bounds, lengths, and the values outside them with a special meaning of a value.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Bounds {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) min_excl: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) max_excl: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) length: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) min_len: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) max_len: Option<usize>,
    /// Values outside the restrictions with a special meaning (keys of herdsman's `special`)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) special: Option<Map<String, Json>>,
}

impl Restrictions {
    /// herdsman `isMinOrMax`: the value is the minimum or the maximum.
    fn is_bound(&self, value: &Json) -> bool {
        value
            .as_f64()
            .is_some_and(|v| self.min == Some(v) || self.max == Some(v))
    }

    /// herdsman `processParameterRead` / `processAttributePostRead` after their own checks: the
    /// type's non-value is `NaN` (`null` here) unless it is the minimum or the maximum, any
    /// other value must be within the restrictions.
    pub(super) fn post_read(&self, name: &str, data_type: u16, value: Json) -> Result<Json> {
        if is_non_value(data_type, &value) {
            return Ok(if self.is_bound(&value) {
                value
            } else {
                Json::Null
            });
        }
        self.check(name, &value)?;
        Ok(value)
    }

    /// herdsman's `isStringOrNumber(value) && value in special`: JavaScript's `in` looks the
    /// value up as a string key, a number as `String(value)` writes it (`255` for 255.0).
    pub(crate) fn is_special(&self, value: &Json) -> bool {
        let Some(special) = &self.special else {
            return false;
        };
        let key = match value {
            Json::String(s) => Cow::Borrowed(s.as_str()),
            // integers as they are (also those past 2^53, herdsman's `bigint`s)
            Json::Number(n) => match n.as_f64() {
                Some(v) if n.is_f64() => Cow::Owned(js::number_to_string(v)),
                _ => Cow::Owned(n.to_string()),
            },
            _ => return false,
        };
        special.contains_key(key.as_ref())
    }

    /// herdsman `processRestrictions`: `Status 'INVALID_VALUE' <name> requires ..` for a value
    /// outside the bounds or lengths.
    pub(crate) fn check(&self, name: &str, value: &Json) -> Result<()> {
        let invalid = |what: String| {
            anyhow!(
                "Status '{}' {name} requires {what}",
                status_name(INVALID_VALUE)
            )
        };
        if let Some(v) = value.as_f64() {
            if let Some(min) = self.min.filter(|m| v < *m) {
                return Err(invalid(format!("min of {min}")));
            }
            if let Some(min) = self.min_excl.filter(|m| v <= *m) {
                return Err(invalid(format!("min exclusive of {min}")));
            }
            if let Some(max) = self.max.filter(|m| v > *m) {
                return Err(invalid(format!("max of {max}")));
            }
            if let Some(max) = self.max_excl.filter(|m| v >= *m) {
                return Err(invalid(format!("max exclusive of {max}")));
            }
        }
        // `value.length`: UTF-16 code units of a string
        let len = match value {
            Json::String(s) => Some(s.encode_utf16().count()),
            Json::Array(a) => Some(a.len()),
            _ => None,
        };
        if let Some(len) = len {
            if let Some(l) = self.length.filter(|l| len != *l) {
                return Err(invalid(format!("length of {l}")));
            }
            if let Some(l) = self.min_len.filter(|l| len < *l) {
                return Err(invalid(format!("min length of {l}")));
            }
            if let Some(l) = self.max_len.filter(|l| len > *l) {
                return Err(invalid(format!("max length of {l}")));
            }
        }
        Ok(())
    }
}

/// herdsman's `ZCL_TYPE_INVALID_BY_TYPE`: whether `value` is the non-value of `data_type`
/// (compared exactly: those of the 56 and 64 bit types are `bigint`s, as herdsman reads them).
fn is_non_value(data_type: u16, value: &Json) -> bool {
    let Ok(t) = u8::try_from(data_type) else {
        return false;
    };
    let unsigned = |bytes: u8| (1i128 << (8 * bytes)) - 1;
    let signed = |bytes: u8| -(1i128 << (8 * bytes - 1));
    let invalid = match t {
        dt::BOOL | dt::UINT8 | dt::ENUM8 => unsigned(1),
        dt::UINT16 | dt::ENUM16 | 0xe8 | 0xe9 => unsigned(2),
        dt::UINT24 => unsigned(3),
        dt::UINT32 | 0xe0..=0xe2 | 0xea => unsigned(4),
        0x24..=0x27 => unsigned(t - 0x1f),
        0x28..=0x2f => signed(t - 0x27),
        _ => return false,
    };
    let v = (value.as_i64().map(i128::from)).or_else(|| value.as_u64().map(i128::from));
    v == Some(invalid)
}

/// What herdsman checks of an attribute written or read by its name, and of its values in
/// incoming frames: `write`, `read`, `default`, its type's non-value and the restrictions of
/// its cluster definition.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct AttributeRules {
    #[serde(rename = "ID")]
    pub(crate) id: u16,
    pub(crate) name: String,
    #[serde(rename = "type", default)]
    pub(crate) data_type: u8,
    #[serde(default)]
    pub(crate) write: bool,
    /// herdsman's `read` (only `false` matters)
    #[serde(default)]
    pub(crate) read: Option<bool>,
    /// boxed: few attributes have one
    #[serde(default)]
    pub(crate) default: Option<Box<Json>>,
    #[serde(flatten)]
    pub(crate) restrictions: Restrictions,
}

impl AttributeRules {
    /// herdsman `processAttributeWrite`: the value to write, or `Status 'NOT_AUTHORIZED' ..` for
    /// an attribute that isn't writable and `Status 'INVALID_VALUE' ..` for a value outside its
    /// restrictions. `null` writes the default; the default and the special values are always
    /// valid.
    pub fn process_write(&self, value: &Json) -> Result<Json> {
        if !self.write {
            bail!(
                "Status '{}' {} ({}) is not writable",
                status_name(NOT_AUTHORIZED),
                self.name,
                self.id
            );
        }
        if value.is_null() {
            return Ok(self.default.as_deref().cloned().unwrap_or(Json::Null));
        }
        if self
            .default
            .as_ref()
            .is_some_and(|d| strict_equal(d, value))
            || self.restrictions.is_special(value)
        {
            return Ok(value.clone());
        }
        self.restrictions.check(&self.name, value)?;
        Ok(value.clone())
    }

    /// herdsman `processAttributePostRead`: the value of a report, read response or write as
    /// converters get it: the default and the special values as they are, the type's
    /// non-value as `NaN` (`null` here), else `Status 'INVALID_VALUE' ..` for a value outside
    /// the restrictions (herdsman leaves the attribute out).
    pub(crate) fn process_post_read(&self, value: Json) -> Result<Json> {
        if value.is_null()
            || self
                .default
                .as_ref()
                .is_some_and(|d| strict_equal(d, &value))
            || self.restrictions.is_special(&value)
        {
            return Ok(value);
        }
        (self.restrictions).post_read(&self.name, u16::from(self.data_type), value)
    }

    /// herdsman `processAttributePreRead`: `Status 'NOT_AUTHORIZED' ..` for an attribute that
    /// isn't readable.
    pub fn process_pre_read(&self) -> Result<()> {
        if self.read == Some(false) {
            bail!(
                "Status '{}' {} ({}) is not readable",
                status_name(NOT_AUTHORIZED),
                self.name,
                self.id
            );
        }
        Ok(())
    }
}

/// JavaScript's `===` of two JSON values (numbers by value; objects never equal another).
fn strict_equal(a: &Json, b: &Json) -> bool {
    match (a, b) {
        (Json::Number(x), Json::Number(y)) => x.as_f64() == y.as_f64(),
        (Json::Array(_) | Json::Object(_), _) => false,
        _ => a == b,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn rules(attribute: Json) -> AttributeRules {
        serde_json::from_value(attribute).expect("rules")
    }

    /// zigbee-herdsman's `processAttributeWrite` (zspec/zcl/utils.ts) on attributes shaped
    /// like its table's; the table's own are checked in `clusters.rs`.
    #[test]
    fn write_checks_like_herdsman() {
        let read_only = rules(json!({"ID": 5, "name": "modelId", "type": 66, "maxLen": 32}));
        assert_eq!(
            read_only
                .process_write(&json!("x"))
                .unwrap_err()
                .to_string(),
            "Status 'NOT_AUTHORIZED' modelId (5) is not writable"
        );
        let level = rules(json!({"ID": 16384, "name": "level", "type": 32,
            "write": true, "max": 254, "special": {"255": "SetToPreviousValue"}}));
        assert_eq!(level.process_write(&json!(200)).unwrap(), json!(200));
        assert_eq!(level.process_write(&json!(255)).unwrap(), json!(255));
        assert_eq!(level.process_write(&json!(255.0)).unwrap(), json!(255.0));
        assert_eq!(
            level.process_write(&json!(254.5)).unwrap_err().to_string(),
            "Status 'INVALID_VALUE' level requires max of 254"
        );
        let excl = rules(json!({"ID": 1, "name": "x", "type": 41, "write": true,
            "minExcl": -10, "maxExcl": 10.5}));
        assert_eq!(
            excl.process_write(&json!(-10)).unwrap_err().to_string(),
            "Status 'INVALID_VALUE' x requires min exclusive of -10"
        );
        assert_eq!(
            excl.process_write(&json!(10.5)).unwrap_err().to_string(),
            "Status 'INVALID_VALUE' x requires max exclusive of 10.5"
        );
        // `null` is the default (or stays `null`), the default is valid whatever the bounds
        let time = rules(
            json!({"ID": 18, "name": "onTransitionTime", "type": 33, "write": true,
            "max": 65534, "default": 65535}),
        );
        assert_eq!(time.process_write(&Json::Null).unwrap(), json!(65535));
        assert_eq!(time.process_write(&json!(65535.0)).unwrap(), json!(65535.0));
        assert_eq!(excl.process_write(&Json::Null).unwrap(), Json::Null);
    }

    /// Restrictions are boxed only when there are some, and read and write as the fields of
    /// their parent, as herdsman's table has them.
    #[test]
    fn restrictions_are_boxed_only_when_given() {
        #[derive(Deserialize, Serialize)]
        struct Parent {
            name: String,
            #[serde(flatten)]
            restrictions: Restrictions,
        }
        for (text, boxed) in [
            (json!({"name": "x"}), false),
            (
                json!({"name": "x", "max": 10.5, "special": {"255": "Unknown"}}),
                true,
            ),
            (json!({"name": "x", "minLen": 1, "maxLen": 32}), true),
        ] {
            let parent: Parent = serde_json::from_value(text.clone()).unwrap();
            assert_eq!(parent.restrictions.0.is_some(), boxed, "{text}");
            assert_eq!(serde_json::to_value(&parent).unwrap(), text);
        }
        let none = rules(json!({"ID": 0, "name": "x", "type": 32, "write": true, "default": 0}));
        assert!(none.restrictions.0.is_none());
        assert_eq!(none.process_write(&Json::Null).unwrap(), json!(0));
    }

    #[test]
    fn special_values_pass_the_restrictions() {
        let r = Restrictions::new(Bounds {
            max: Some(10.0),
            special: Some(Map::from_iter([("255".into(), json!("Unknown"))])),
            ..Bounds::default()
        });
        assert!(r.is_special(&json!(255)));
        // `255.0 in special`: the key is `String(255.0)`, "255"
        assert!(r.is_special(&json!(255.0)));
        assert!(r.is_special(&json!("255")));
        // only strings and numbers (`isStringOrNumber`)
        let null = Restrictions::new(Bounds {
            special: Some(Map::from_iter([("null".into(), json!("x"))])),
            ..Bounds::default()
        });
        assert!(!null.is_special(&Json::Null));
        assert!(r.check("x", &json!(255)).is_err());
        // `"é".length` is 1, a surrogate pair 2
        let len = Restrictions::new(Bounds {
            max_len: Some(2),
            ..Bounds::default()
        });
        assert!(len.check("x", &json!("éé")).is_ok());
        assert!(len.check("x", &json!("😀😀")).is_err());
    }

    /// zigbee-herdsman's `processAttributePostRead` (zspec/zcl/utils.ts).
    #[test]
    fn incoming_values_like_herdsman() {
        let int16 = rules(json!({"ID": 0, "name": "x", "type": 41, "min": -1000, "max": 1000}));
        assert_eq!(int16.process_post_read(json!(-32768)).unwrap(), Json::Null);
        assert_eq!(int16.process_post_read(json!(-5)).unwrap(), json!(-5));
        assert_eq!(
            int16
                .process_post_read(json!(1001))
                .unwrap_err()
                .to_string(),
            "Status 'INVALID_VALUE' x requires max of 1000"
        );
        // the non-value that is the bound stays
        let uint8 = rules(json!({"ID": 0, "name": "x", "type": 32, "max": 255}));
        assert_eq!(uint8.process_post_read(json!(255)).unwrap(), json!(255));
        // `bigint` non-values of the 56 / 64 bit types
        let uint64 = rules(json!({"ID": 0, "name": "x", "type": 39}));
        assert_eq!(
            uint64.process_post_read(json!(u64::MAX)).unwrap(),
            Json::Null
        );
        let int56 = rules(json!({"ID": 0, "name": "x", "type": 46}));
        assert_eq!(
            int56.process_post_read(json!(-(1i64 << 55))).unwrap(),
            Json::Null
        );
        assert_eq!(int56.process_post_read(json!(-1)).unwrap(), json!(-1));
        // types without a non-value
        let string = rules(json!({"ID": 0, "name": "x", "type": 66}));
        assert_eq!(string.process_post_read(json!("")).unwrap(), json!(""));
    }

    #[test]
    fn unreadable_attribute() {
        let r = rules(json!({"ID": 0, "name": "newMobileNode", "type": 33, "read": false}));
        assert_eq!(
            r.process_pre_read().unwrap_err().to_string(),
            "Status 'NOT_AUTHORIZED' newMobileNode (0) is not readable"
        );
        assert!(
            rules(json!({"ID": 0, "name": "a"}))
                .process_pre_read()
                .is_ok()
        );
    }
}
