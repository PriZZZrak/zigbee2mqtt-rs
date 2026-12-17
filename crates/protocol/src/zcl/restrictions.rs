//! herdsman's restrictions of attribute values and command parameters (`processRestrictions`)
//! and its checks of an attribute before it is written or read (`processAttributeWrite`,
//! `processAttributePreRead`).

use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value as Json};

use super::status::status_name;

const NOT_AUTHORIZED: u8 = 0x7e;
const INVALID_VALUE: u8 = 0x87;

/// herdsman's `Restrictions` of a value: bounds, lengths, and the values outside them with a
/// special meaning.
#[derive(Clone, Debug, Default, Deserialize, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Restrictions {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_excl: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_excl: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub length: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min_len: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_len: Option<usize>,
    /// Values outside the restrictions with a special meaning (keys of herdsman's `special`)
    #[serde(skip_serializing_if = "Option::is_none")]
    pub special: Option<Map<String, Json>>,
}

impl Restrictions {
    /// `value in special`: JavaScript's `in` looks the value up as a string key.
    pub fn is_special(&self, value: &Json) -> bool {
        let key = value
            .as_str()
            .map_or_else(|| value.to_string(), String::from);
        self.special.as_ref().is_some_and(|s| s.contains_key(&key))
    }

    /// herdsman `processRestrictions`: `Status 'INVALID_VALUE' <name> requires ..` for a value
    /// outside the bounds or lengths.
    pub fn check(&self, name: &str, value: &Json) -> Result<()> {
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

/// What herdsman checks of an attribute written or read by its name: `write`, `read`,
/// `default` and the restrictions of its cluster definition.
#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct AttributeRules {
    #[serde(rename = "ID")]
    pub id: u16,
    pub name: String,
    #[serde(default)]
    pub write: bool,
    /// herdsman's `read` (only `false` matters)
    #[serde(default)]
    pub read: Option<bool>,
    #[serde(default)]
    pub default: Option<Json>,
    #[serde(flatten)]
    pub restrictions: Restrictions,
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
            return Ok(self.default.clone().unwrap_or(Json::Null));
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

    #[test]
    fn special_values_pass_the_restrictions() {
        let r = Restrictions {
            max: Some(10.0),
            special: Some(Map::from_iter([("255".into(), json!("Unknown"))])),
            ..Restrictions::default()
        };
        assert!(r.is_special(&json!(255)));
        assert!(r.check("x", &json!(255)).is_err());
        // `"é".length` is 1, a surrogate pair 2
        let len = Restrictions {
            max_len: Some(2),
            ..Restrictions::default()
        };
        assert!(len.check("x", &json!("éé")).is_ok());
        assert!(len.check("x", &json!("😀😀")).is_err());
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
