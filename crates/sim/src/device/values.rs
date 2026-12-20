//! Numbers in attribute values.

use zigbee_zcl::Value;

use super::Attributes;

/// The nearest whole number.
#[expect(
    clippy::cast_possible_truncation,
    reason = "a float cast saturates, and no attribute is near the limits of i64"
)]
pub(super) fn whole(v: f64) -> i64 {
    v.round() as i64
}

/// `v` as a byte, limited to its range.
pub(super) fn byte(v: f64) -> u8 {
    u8::try_from(whole(v).clamp(0, 0xFF)).unwrap_or(0xFF)
}

/// `v` as a word, limited to its range.
pub(super) fn word(v: f64) -> u16 {
    u16::try_from(whole(v).clamp(0, 0xFFFF)).unwrap_or(0xFFFF)
}

/// The number `v` in the type `like` has.
pub(super) fn same_type(like: &Value, v: f64) -> Value {
    let unsigned = u64::try_from(whole(v).max(0)).unwrap_or(0);
    match like {
        Value::Bool(_) => Value::bool(v != 0.0),
        Value::Bits(t, _) => Value::Bits(*t, unsigned),
        Value::Uint(t, _) => Value::Uint(*t, unsigned),
        Value::Int(t, _) => Value::Int(*t, whole(v)),
        Value::Enum(t, _) => Value::Enum(*t, word(v)),
        Value::Float(t, _) => Value::Float(*t, v),
        other => other.clone(),
    }
}

/// An attribute as a number.
pub(super) fn number(attributes: &Attributes, id: u16) -> Option<f64> {
    attributes.get(&id).and_then(Value::as_f64)
}

/// Change a numeric attribute, keeping its type; `false` when the device doesn't have it.
pub(super) fn set_number(attributes: &mut Attributes, id: u16, v: f64) -> bool {
    let Some(slot) = attributes.get_mut(&id) else {
        return false;
    };
    *slot = same_type(slot, v);
    true
}
