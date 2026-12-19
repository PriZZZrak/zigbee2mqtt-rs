//! herdsman's `utils.*` helpers as global functions: `to_number`, `assert_string`,
//! `assert_number`, `assert_array`, `get_from_lookup`, `on_off`, `precision_round`, `add_action_group`,
//! `postfix_with_endpoint_name`; JavaScript's `Number(v)` / `String(v)` / `!!v` / `Math.round(v)`
//! / `JSON.parse(s)` / `JSON.stringify(v)` / `v.toFixed(n)` / `parseInt(v, radix)` / `v.toString(radix)` as `js_number`, `js_string`,
//! `js_truthy`, `math_round`, `parse_json`, `json_stringify`, `to_fixed`; `logger.warning(text)` as
//! `log_warning(text)`; `Date.now()` / `new Date().getTimezoneOffset()` as `date_now`,
//! `timezone_offset`; `new Date(ms).toISOString()` as `date_iso(ms)` (`date_iso()` for now), `utils.toLocalISOString` as `date_local_iso`;
//! a color as HSV as `color_to_hsv`.

use rhai::{Array, Dynamic, Engine, FuncRegistration, Map};

use super::super::RhaiResult;
use super::super::convert::{strings, to_json};
use crate::utils;
use protocol::js;
use protocol::types::OnOff;

/// `utils.toNumber` / `utils.assertNumber` on a script value: `()` is a missing value, which
/// herdsman reports as `got undefined (undefined)` (JSON null would be `object`).
fn number(
    value: &Dynamic,
    property: Option<&str>,
    check: fn(&serde_json::Value, Option<&str>) -> anyhow::Result<f64>,
) -> RhaiResult<f64> {
    let result = if value.is_unit() {
        Err(utils::not_a_number("undefined", "undefined", property))
    } else {
        check(&to_json(value), property)
    };
    result.map_err(|e| e.to_string().into())
}

/// `Number(value)` of a script value; a float is read as it is (JSON has no NaN)
fn js_number(value: &Dynamic) -> f64 {
    value
        .as_float()
        .unwrap_or_else(|_| js::number(&to_json(value)))
}

/// `String(value)` of a script value; a float is formatted as it is (`NaN`, `Infinity`)
fn js_string(value: &Dynamic) -> String {
    value
        .as_float()
        .map_or_else(|_| js::string(&to_json(value)), js::number_to_string)
}

/// A radix of `toString(radix)` / `parseInt(v, radix)`: JavaScript's `RangeError` outside 2..=36
/// (`parseInt` would give NaN, which no port relies on).
fn radix_of(radix: i64) -> RhaiResult<u32> {
    u32::try_from(radix)
        .ok()
        .filter(|r| (2..=36).contains(r))
        .ok_or_else(|| "RangeError: toString() radix must be between 2 and 36".into())
}

/// A lookup of a script: `#{ off: 0, on: 1 }` (keys sorted) or `[["on", 1], ["off", 0]]`
/// (herdsman's order, for the keys listed in the error).
fn lookup_pairs(lookup: &Dynamic) -> RhaiResult<Vec<(String, Dynamic)>> {
    if let Some(map) = lookup.clone().try_cast::<Map>() {
        return Ok(map.into_iter().map(|(k, v)| (k.to_string(), v)).collect());
    }
    lookup
        .clone()
        .into_array()
        .map_err(|_| "get_from_lookup: the lookup must be a map or an array of [key, value]")?
        .into_iter()
        .map(|pair| match pair.into_array() {
            Ok(mut a) if a.len() == 2 => {
                let value = a.pop().unwrap_or_default();
                Ok((a[0].to_string(), value))
            }
            _ => Err("get_from_lookup: lookup entries must be [key, value]".into()),
        })
        .collect()
}

/// These are deterministic, so the optimizer may evaluate calls with constant arguments at compile
/// time; a function reading state, time or a counter needs `.with_volatility(true)` (see `device`
/// in `script/mod.rs`).
pub(in crate::script) fn register_utils(engine: &mut Engine) {
    // utils.getFromLookup(value, lookup): the value of the key (as given, lower or upper case)
    engine.register_fn(
        "get_from_lookup",
        |value: Dynamic, lookup: Dynamic| -> RhaiResult<Dynamic> {
            let pairs = lookup_pairs(&lookup)?;
            utils::get_from_lookup(&to_json(&value), &pairs)
                .cloned()
                .map_err(|e| e.to_string().into())
        },
    );
    // `Date.now()` (milliseconds since 1970) and `new Date().getTimezoneOffset()` (minutes,
    // UTC minus local time): volatile, the optimizer would evaluate them once
    FuncRegistration::new("date_now")
        .with_volatility(true)
        .register_into_engine(engine, || {
            i64::try_from(utils::date_now()).unwrap_or(i64::MAX)
        });
    FuncRegistration::new("timezone_offset")
        .with_volatility(true)
        .register_into_engine(engine, || {
            -i64::from(chrono::Local::now().offset().local_minus_utc()) / 60
        });
    // `new Date(ms).toISOString()`, `new Date().toISOString()`
    engine.register_fn("date_iso", |ms: Dynamic| -> RhaiResult<String> {
        utils::date_iso(js::number(&to_json(&ms))).map_err(|e| e.to_string().into())
    });
    FuncRegistration::new("date_iso")
        .with_volatility(true)
        .register_into_engine(engine, || {
            #[expect(clippy::cast_precision_loss, reason = "milliseconds fit in 2^53")]
            let now = utils::date_now() as f64;
            utils::date_iso(now).unwrap_or_default()
        });
    // `utils.toLocalISOString(new Date(ms))`, `utils.toLocalISOString(new Date())`
    engine.register_fn("date_local_iso", |ms: Dynamic| -> RhaiResult<String> {
        utils::date_local_iso(js::number(&to_json(&ms))).map_err(|e| e.to_string().into())
    });
    FuncRegistration::new("date_local_iso")
        .with_volatility(true)
        .register_into_engine(engine, || utils::local_iso_string(chrono::Local::now()));
    // `value ? "ON" : "OFF"` (JavaScript truthiness)
    engine.register_fn("on_off", |value: Dynamic| -> String {
        OnOff::from(js::truthy(&to_json(&value)))
            .as_str()
            .to_string()
    });
    // JavaScript's `Number(value)` (NaN when it isn't a number) and `Math.round(value)`
    engine.register_fn("js_number", |value: Dynamic| -> f64 { js_number(&value) });
    // `Number.parseFloat(value)` (NaN when it doesn't start with a number)
    engine.register_fn("js_parse_float", |value: Dynamic| -> f64 {
        js::parse_float(&to_json(&value))
    });
    // `Number.parseInt(value, 10)` (NaN when it doesn't start with an integer)
    engine.register_fn("js_parse_int", |value: Dynamic| -> f64 {
        js::parse_int(&to_json(&value))
    });
    // `Number.parseInt(value, radix)`
    engine.register_fn(
        "js_parse_int",
        |value: Dynamic, radix: i64| -> RhaiResult<f64> {
            Ok(js::parse_int_radix(&js_string(&value), radix_of(radix)?))
        },
    );
    // `String(value)` (`${value}` in a template literal): `50` for 50.0, "NaN", ...
    engine.register_fn("js_string", |value: Dynamic| -> String {
        js_string(&value)
    });
    // `Number(value).toString(radix)`
    engine.register_fn(
        "js_string",
        |value: Dynamic, radix: i64| -> RhaiResult<String> {
            Ok(js::to_string_radix(js_number(&value), radix_of(radix)?))
        },
    );
    engine.register_fn("math_round", |value: Dynamic| -> f64 {
        js::math_round(js_number(&value))
    });
    // `JSON.parse(text)`, throwing on invalid JSON
    // `!!v`
    engine.register_fn("js_truthy", |value: Dynamic| js::truthy(&to_json(&value)));
    // `JSON.stringify(v)`
    engine.register_fn("json_stringify", |value: Dynamic| {
        to_json(&value).to_string()
    });
    // herdsman's `logger.debug(text, NS)`: shown with `advanced.log_level: debug`
    engine.register_fn("log_debug", |text: &str| tracing::debug!("{text}"));
    // herdsman's `logger.info(text, NS)`
    engine.register_fn("log_info", |text: &str| tracing::info!("{text}"));
    // herdsman's `logger.warning(text, NS)`
    engine.register_fn("log_warning", |text: &str| tracing::warn!("{text}"));
    // herdsman's `logger.error(text, NS)`
    engine.register_fn("log_error", |text: &str| tracing::error!("{text}"));
    engine.register_fn("parse_json", |text: &str| -> RhaiResult<Dynamic> {
        serde_json::from_str::<serde_json::Value>(text)
            .map(|v| super::super::convert::to_dyn(&v))
            .map_err(|e| e.to_string().into())
    });
    // utils.toNumber(value, property): parseFloat, herdsman's error when it isn't a number
    engine.register_fn(
        "to_number",
        |value: Dynamic, property: &str| -> RhaiResult<f64> {
            number(&value, Some(property), utils::to_number)
        },
    );
    // utils.toNumber(value): the error says "Value is not a number"
    engine.register_fn("to_number", |value: Dynamic| -> RhaiResult<f64> {
        number(&value, None, utils::to_number)
    });
    // JavaScript's `typeof v === "number"`: an integer or a float (NaN included)
    engine.register_fn("is_number", |v: Dynamic| v.is_int() || v.is_float());
    // JavaScript's `Number.isInteger(v)`: an integer, or a finite float without a fraction
    engine.register_fn("is_integer", |v: Dynamic| {
        v.is_int()
            || v.as_float()
                .is_ok_and(|f| f.is_finite() && f.fract() == 0.0)
    });
    // utils.isDummyDevice(device): the device of an exposes function is herdsman's dummy device
    engine.register_fn("is_dummy_device", |device: Map| {
        device.contains_key("is_dummy_device")
    });
    // device.getEndpoint(id): the endpoint of `device.endpoints` with this ID, else ()
    engine.register_fn("get_endpoint", |device: Map, id: i64| {
        let endpoints = device
            .get("endpoints")
            .and_then(Dynamic::read_lock::<Array>);
        endpoints
            .and_then(|eps| {
                eps.iter()
                    .find(|ep| {
                        ep.read_lock::<Map>()
                            .and_then(|m| m.get("id").and_then(|i| i.as_int().ok()))
                            == Some(id)
                    })
                    .cloned()
            })
            .unwrap_or(Dynamic::UNIT)
    });
    // utils.assertString(value, property) / utils.assertNumber(value, property)
    engine.register_fn(
        "assert_string",
        |value: Dynamic, property: &str| -> RhaiResult<()> {
            utils::assert_string(&to_json(&value), Some(property))
                .map(|_| ())
                .map_err(|e| e.to_string().into())
        },
    );
    engine.register_fn("assert_string", |value: Dynamic| -> RhaiResult<()> {
        utils::assert_string(&to_json(&value), None)
            .map(|_| ())
            .map_err(|e| e.to_string().into())
    });
    // utils.assertArray(value, property)
    engine.register_fn(
        "assert_array",
        |value: Dynamic, property: &str| -> RhaiResult<()> {
            utils::assert_array(&to_json(&value), Some(property))
                .map(|_| ())
                .map_err(|e| e.to_string().into())
        },
    );
    // utils.assertObject(value, property), utils.assertObject(value)
    fn object(value: &Dynamic, property: Option<&str>) -> RhaiResult<()> {
        utils::assert_object(&to_json(value), property)
            .map(|_| ())
            .map_err(|e| e.to_string().into())
    }
    engine.register_fn(
        "assert_object",
        |value: Dynamic, property: &str| -> RhaiResult<()> { object(&value, Some(property)) },
    );
    engine.register_fn("assert_object", |value: Dynamic| -> RhaiResult<()> {
        object(&value, None)
    });
    engine.register_fn(
        "assert_number",
        |value: Dynamic, property: &str| -> RhaiResult<()> {
            number(&value, Some(property), utils::assert_number).map(|_| ())
        },
    );
    // utils.assertNumber(value): the error says "Value"
    engine.register_fn("assert_number", |value: Dynamic| -> RhaiResult<()> {
        number(&value, None, utils::assert_number).map(|_| ())
    });
    // utils.addActionGroup(payload, msg, model)
    // `libColor.Color.fromConverterArg(value)` as HSV, an RGB color through
    // `rgb.gammaCorrected().toXY().toHSV()`; a missing part is herdsman's `null`
    engine.register_fn("color_to_hsv", |value: Dynamic| -> RhaiResult<Map> {
        use crate::light::Color;
        let hsv = match Color::from_converter_arg(&to_json(&value)).map_err(|e| e.to_string())? {
            Color::Hsv(hsv) => hsv,
            Color::Rgb(rgb) => rgb.gamma_corrected().to_xy().to_hsv(),
            // herdsman's `color.hsv` is null for a color given as x and y
            Color::Xy(_) => return Err("Cannot read properties of null (reading 'hue')".into()),
        };
        let part = |v: Option<f64>| v.map_or(Dynamic::UNIT, Dynamic::from_float);
        Ok(Map::from_iter([
            ("hue".into(), part(hsv.hue)),
            ("saturation".into(), part(hsv.saturation)),
            ("value".into(), part(hsv.value)),
        ]))
    });
    engine.register_fn("add_action_group", |payload: &mut Map, msg: Map| {
        if let Some(g) = msg
            .get("group_id")
            .and_then(|g| g.as_int().ok())
            .filter(|g| *g != 0)
        {
            payload.insert("action_group".into(), Dynamic::from(g));
        }
    });
    // utils.postfixWithEndpointName(value, msg, model, meta)
    engine.register_fn(
        "postfix_with_endpoint_name",
        |value: &str, msg: Map, meta: Map| -> String {
            let get = |k: &str| meta.get(k).cloned().unwrap_or(Dynamic::UNIT);
            let skip = strings(&get("multi_endpoint_skip"));
            if get("multi_endpoint").as_bool() != Ok(true) || skip.iter().any(|s| s == value) {
                return value.to_string();
            }
            let name = if get("endpoints_defined").as_bool() == Ok(true) {
                msg.get("endpoint_name")
                    .filter(|n| !n.is_unit())
                    .map(ToString::to_string)
            } else {
                msg.get("endpoint").map(ToString::to_string)
            };
            match name {
                Some(n) => format!("{value}_{n}"),
                None => value.to_string(),
            }
        },
    );
    engine.register_fn("precision_round", |v: f64, n: i64| {
        crate::precision_round(v, n.clamp(0, 10) as u32)
    });
    engine.register_fn("precision_round", |v: i64, n: i64| {
        crate::precision_round(v as f64, n.clamp(0, 10) as u32)
    });
    // `v.toFixed(n)`, a string
    engine.register_fn("to_fixed", |v: f64, n: i64| {
        js::to_fixed(v, usize::try_from(n).unwrap_or(0))
    });
    engine.register_fn("to_fixed", |v: i64, n: i64| {
        js::to_fixed(v as f64, usize::try_from(n).unwrap_or(0))
    });
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::{Value as Json, json};

    use crate::DeviceStore;
    use crate::script::convert::to_json;

    fn eval(script: &str) -> Result<Json, String> {
        let (engine, _) = crate::script::engine(Arc::new(DeviceStore::default()));
        engine
            .eval::<rhai::Dynamic>(script)
            .map(|d| to_json(&d))
            .map_err(|e| e.to_string())
    }

    /// `utils.getFromLookup`: the key as given, lower or upper case; herdsman's error lists the
    /// keys (integers ascending, then the others in order).
    /// `utils.toNumber(value)` without a property: herdsman's message says "Value".
    #[test]
    fn to_number_without_property() {
        assert_eq!(eval(r#"to_number("21.5")"#), Ok(json!(21.5)));
        let err = eval(r#"to_number("x")"#).unwrap_err();
        assert!(
            err.contains("Value is not a number, got string (x)"),
            "{err}"
        );
    }

    /// `v.toString(radix)` and `parseInt(v, radix)`, NaN included (values from Node); NaN stays NaN
    /// through `Number(v)` / `String(v)`
    #[test]
    fn radix_and_nan() {
        let s = |script: &str| eval(script).map(|v| v.as_str().map(str::to_string));
        for (script, expected) in [
            (r#"js_string(js_number("abc"), 16)"#, "NaN"),
            ("js_string(js_parse_int(\"x\"))", "NaN"),
            ("js_string(255, 16)", "ff"),
            ("js_string(-5, 16)", "-5"),
            ("js_string(1.5, 16)", "1.8"),
            ("js_string(70000, 16)", "11170"),
        ] {
            assert_eq!(s(script), Ok(Some(expected.into())), "{script}");
        }
        for (script, expected) in [
            (r#"js_parse_int("aN", 16)"#, 10),
            (r#"js_parse_int("-5", 16)"#, -5),
            (r#"js_parse_int("0N", 16)"#, 0),
        ] {
            assert_eq!(eval(script), Ok(json!(expected)), "{script}");
        }
        // Rhai's float `==` compares with a relative epsilon that makes NaN equal to 0 (not to 1 or
        // to itself): scripts test `is_nan()` first
        let nan = r#"let a = js_parse_int("x"); [js_number(a).is_nan(), a == 0, a == 1, a == a]"#;
        assert_eq!(eval(nan), Ok(json!([true, true, false, false])));
        let err = eval("js_string(1, 37)").unwrap_err();
        assert!(err.contains("radix must be between 2 and 36"), "{err}");
    }

    /// `typeof v === "number"` and `Number.isInteger(v)`
    #[test]
    fn number_checks() {
        let check = |f: &str, v: &str| eval(&format!("{f}({v})"));
        for v in ["1", "1.5", "js_number(\"x\")"] {
            assert_eq!(check("is_number", v), Ok(json!(true)), "{v}");
        }
        for v in ["\"1\"", "()", "true"] {
            assert_eq!(check("is_number", v), Ok(json!(false)), "{v}");
        }
        for v in ["1", "-3", "2.0"] {
            assert_eq!(check("is_integer", v), Ok(json!(true)), "{v}");
        }
        for v in ["1.5", "js_number(\"x\")", "1.0 / 0.0", "\"1\"", "()"] {
            assert_eq!(check("is_integer", v), Ok(json!(false)), "{v}");
        }
    }

    /// `Date.now()` and `getTimezoneOffset()` are read when the script runs, not when it is
    /// compiled.
    #[test]
    fn clock() {
        let (engine, _) = crate::script::engine(Arc::new(DeviceStore::default()));
        let ast = engine.compile("[date_now(), timezone_offset()]").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(5));
        let before = chrono::Utc::now().timestamp_millis();
        let values = engine.eval_ast::<rhai::Array>(&ast).unwrap();
        let now = values[0].as_int().unwrap();
        assert!((before..=chrono::Utc::now().timestamp_millis()).contains(&now));
        let offset = -i64::from(chrono::Local::now().offset().local_minus_utc()) / 60;
        assert_eq!(values[1].as_int().unwrap(), offset);
    }

    /// `new Date(ms).toISOString()`, as Node prints it.
    #[test]
    fn date_iso() {
        assert_eq!(eval("date_iso(0)"), Ok(json!("1970-01-01T00:00:00.000Z")));
        assert_eq!(
            eval("date_iso(1765787400123.9)"),
            Ok(json!("2025-12-15T08:30:00.123Z"))
        );
        assert_eq!(
            eval("date_iso(253402300800000)"),
            Ok(json!("+010000-01-01T00:00:00.000Z"))
        );
        assert_eq!(eval("date_iso(-1)"), Ok(json!("1969-12-31T23:59:59.999Z")));
        assert!(eval("date_iso(9e15)").is_err());
        assert!(eval(r#"date_iso("x")"#).is_err());
        assert!(eval("date_iso()").unwrap().as_str().unwrap().ends_with('Z'));
    }

    /// `utils.toLocalISOString(new Date(ms))`: the local time and its offset.
    #[test]
    fn date_local_iso() {
        let t = chrono::DateTime::from_timestamp_millis(1_765_787_400_123).unwrap();
        let local = t.with_timezone(&chrono::Local);
        let expected = local.format("%Y-%m-%dT%H:%M:%S%:z").to_string();
        assert_eq!(eval("date_local_iso(1765787400123)"), Ok(json!(expected)));
        assert!(eval("date_local_iso(9e15)").is_err());
        let now = eval("date_local_iso()").unwrap();
        assert_eq!(
            now.as_str().unwrap().len(),
            "2026-12-15T09:30:00+01:00".len()
        );
    }

    #[test]
    fn get_from_lookup() {
        assert_eq!(
            eval(r#"get_from_lookup("ON", #{ off: 0, on: 1 })"#),
            Ok(json!(1))
        );
        assert_eq!(
            eval(r#"get_from_lookup(2, #{ "2": "b", "10": "a" })"#),
            Ok(json!("b"))
        );
        let err = eval(r#"get_from_lookup("x", #{ "10": 1, "2": 2, b: 3 })"#).unwrap_err();
        assert!(err.contains("Key 'x' not found in: [2, 10, b]"), "{err}");
        let err = eval(r#"get_from_lookup("x", [["on", 1], ["off", 0]])"#).unwrap_err();
        assert!(err.contains("Key 'x' not found in: [on, off]"), "{err}");
    }

    #[test]
    fn on_off() {
        assert_eq!(
            eval("[on_off(1), on_off(0), on_off(()), on_off(\"x\"), on_off(false)]"),
            Ok(json!(["ON", "OFF", "OFF", "ON", "OFF"]))
        );
    }

    /// `v.toFixed(n)` is a string; `JSON.stringify` writes a Rhai map's keys sorted (its order);
    /// `!!v`.
    #[test]
    fn to_fixed_stringify_truthy() {
        assert_eq!(
            eval("[to_fixed((75 - 70) * 1.7, 1), to_fixed(51, 1), to_fixed(1.25, 1)]"),
            Ok(json!(["8.5", "51.0", "1.3"]))
        );
        assert_eq!(
            eval(r#"json_stringify(#{ b: [1, 2.5], a: "x" })"#),
            Ok(json!(r#"{"a":"x","b":[1,2.5]}"#))
        );
        assert_eq!(
            eval(
                r#"[js_truthy(()), js_truthy(0), js_truthy(""), js_truthy(1), js_truthy("0"), js_truthy(false)]"#
            ),
            Ok(json!([false, false, false, true, true, false]))
        );
    }

    /// herdsman's `utils.assertString` / `assertNumber` wording.
    #[test]
    fn asserts() {
        assert_eq!(
            eval(r#"assert_string("celsius", "temperature_unit")"#),
            Ok(json!(null))
        );
        let err = eval(r#"assert_string(1, "temperature_unit")"#).unwrap_err();
        assert!(
            err.contains("'temperature_unit' is not a string, got number (1)"),
            "{err}"
        );
        let err = eval(r#"assert_number("1", "x")"#).unwrap_err();
        assert!(err.contains("'x' is not a number, got string (1)"), "{err}");
        // a missing value (herdsman's undefined), with and without the property
        let err = eval(r#"assert_number(#{}.missing)"#).unwrap_err();
        assert!(
            err.contains("Value is not a number, got undefined (undefined)"),
            "{err}"
        );
        assert_eq!(eval(r#"assert_array([1], "zones")"#), Ok(json!(null)));
        let err = eval(r#"assert_array(3, "zones")"#).unwrap_err();
        assert!(
            err.contains("'zones' is not an array, got number (3)"),
            "{err}"
        );
        let err = eval(r#"assert_object("1", "x must be an object")"#).unwrap_err();
        assert!(
            err.contains(r#"x must be an object is not a object, got string ("1")"#),
            "{err}"
        );
        let err = eval("assert_object(3)").unwrap_err();
        assert!(
            err.contains("undefined is not a object, got number (3)"),
            "{err}"
        );
        let err = eval(r#"to_number((), "power_breaker")"#).unwrap_err();
        assert!(
            err.contains("'power_breaker' is not a number, got undefined (undefined)"),
            "{err}"
        );
    }
}
