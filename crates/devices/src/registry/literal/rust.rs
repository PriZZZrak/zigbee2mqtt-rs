//! The index fields of a script's definitions as Rust: `build.rs` writes each definition as an
//! `IndexEntry` of static data (`registry::loader::bundled::BUNDLED_INDEX`), so the registry
//! borrows the bundled index instead of parsing and copying it. What a script writes that
//! herdsman-converters' `Fingerprint` has no field for, or a number out of the field's range,
//! fails the build here. In the generated code `B` is `Cow::Borrowed`, `F` `Fingerprint` and `E`
//! `FingerprintEndpoint`.

use super::Value;

/// herdsman's model index key of a fingerprint without a modelID (`registry::NO_MODEL_ID`).
const NO_MODEL_ID: &str = "null";

/// A definition of the bundled index.
#[derive(Debug)]
pub struct Entry {
    /// The `IndexEntry { .. }` expression
    pub code: String,
    /// The lower case modelIDs the model index lists it under (its zigbee models, its
    /// fingerprints' modelIDs)
    pub models: Vec<String>,
}

type Result<T> = std::result::Result<T, String>;

/// The entries of the `definitions` of bundled script number `script` (in the order of its
/// `device(..)` calls).
pub fn entries(definitions: &[Value], script: usize) -> Result<Vec<Entry>> {
    (definitions.iter().enumerate())
        .map(|(position, d)| entry(d, script, position))
        .collect()
}

fn entry(definition: &Value, script: usize, position: usize) -> Result<Entry> {
    let fields = map(definition, "a definition")?;
    let model = (field(fields, "model")).ok_or("model is missing")?;
    let model = string(model, "model")?;
    let zigbee_model = match field(fields, "zigbee_model") {
        Some(v) => list(v, "zigbee_model")?
            .iter()
            .map(|m| string(m, "a zigbee_model"))
            .collect::<Result<Vec<_>>>()?,
        None => vec![],
    };
    let fingerprint = match field(fields, "fingerprint") {
        Some(v) => list(v, "fingerprint")?,
        None => &[],
    };
    let mut models: Vec<String> = zigbee_model.iter().map(|m| m.to_lowercase()).collect();
    for f in fingerprint {
        let model_id = field(map(f, "a fingerprint")?, "model_id");
        let model_id = model_id.map_or(Ok(NO_MODEL_ID), |m| string(m, "model_id"))?;
        models.push(model_id.to_lowercase());
    }
    let white_label = match field(fields, "white_label") {
        Some(v) => list(v, "white_label")?
            .iter()
            .map(|w| {
                let fingerprint = field(map(w, "a white label")?, "fingerprint");
                fingerprints(fingerprint.map_or(Ok(&[][..]), |f| list(f, "fingerprint"))?)
            })
            .collect::<Result<Vec<_>>>()?,
        None => vec![],
    };
    let code = format!(
        "IndexEntry{{script:ScriptRef::Bundled({script}),source:Source::Native,position:{position},\
         model:B({}),zigbee_model:{},fingerprint:{},white_label:{}}}",
        quoted(model),
        slice(zigbee_model.iter().map(|m| format!("B({})", quoted(m)))),
        fingerprints(fingerprint)?,
        slice(white_label.into_iter()),
    );
    Ok(Entry { code, models })
}

/// `B(&[F{..},..])`
fn fingerprints(items: &[Value]) -> Result<String> {
    let items = items.iter().map(fingerprint).collect::<Result<Vec<_>>>()?;
    Ok(slice(items.into_iter()))
}

/// `F{field:value,..,..F::EMPTY}`, a field per key of herdsman-converters' `Fingerprint`.
fn fingerprint(v: &Value) -> Result<String> {
    let mut code = String::from("F{");
    let fields = unique(map(v, "a fingerprint")?)?;
    for (key, v) in fields {
        let (name, value) = match key.as_str() {
            "model_id" | "manufacturer_name" | "sw_build_id" | "date_code" | "power_source" => {
                let name = match key.as_str() {
                    "sw_build_id" => "software_build_id",
                    key => key,
                };
                (name, format!("Some(B({}))", quoted(string(v, key)?)))
            }
            "type" => (
                "device_type",
                format!("Some(DeviceType::{})", device_type(string(v, key)?)?),
            ),
            "app_version" => ("application_version", unsigned(v, key, u64::MAX.into())?),
            "hardware_version" | "stack_version" | "zcl_version" => {
                (key.as_str(), unsigned(v, key, u64::MAX.into())?)
            }
            "manufacturer_id" => (key.as_str(), unsigned(v, key, u16::MAX.into())?),
            "ieee_addr" => (
                key.as_str(),
                // lower case like `IeeePattern::try_from`; `from_static` checks the form
                format!(
                    "Some(IeeePattern::from_static({}))",
                    quoted(&string(v, key)?.to_ascii_lowercase())
                ),
            ),
            "endpoints" => {
                let endpoints = list(v, key)?.iter().map(endpoint);
                let endpoints = endpoints.collect::<Result<Vec<_>>>()?;
                (
                    key.as_str(),
                    format!("Some({})", slice(endpoints.into_iter())),
                )
            }
            "priority" => (key.as_str(), integer(v, key)?.to_string()),
            _ => return Err(format!("a fingerprint has no field '{key}'")),
        };
        code.push_str(&format!("{name}:{value},"));
    }
    code.push_str(complete(fields.len(), 14, "..F::EMPTY}"));
    Ok(code)
}

/// `E{field:value,..,..E::EMPTY}` of a fingerprint's `endpoints`.
fn endpoint(v: &Value) -> Result<String> {
    let mut code = String::from("E{");
    let fields = unique(map(v, "an endpoint")?)?;
    for (key, v) in fields {
        let value = match key.as_str() {
            "id" => unsigned(v, key, u8::MAX.into())?,
            "profile_id" | "device_id" => unsigned(v, key, u16::MAX.into())?,
            "input_clusters" | "output_clusters" => {
                let clusters = list(v, key)?.iter().map(|c| {
                    let id = integer(c, key)?;
                    u16::try_from(id).map_err(|_| format!("{key}: {id} is not a cluster ID"))
                });
                let clusters = clusters.collect::<Result<Vec<_>>>()?;
                format!("Some(B(&{clusters:?}))")
            }
            _ => return Err(format!("a fingerprint's endpoint has no field '{key}'")),
        };
        code.push_str(&format!("{key}:{value},"));
    }
    code.push_str(complete(fields.len(), 5, "..E::EMPTY}"));
    Ok(code)
}

/// The end of a struct expression: `}` when the script gives all of its `fields` (the
/// struct update would have nothing to fill), else `rest`.
fn complete(given: usize, fields: usize, rest: &'static str) -> &'static str {
    if given == fields { "}" } else { rest }
}

/// A Rust string literal of `s` (`\u{0}`, not `{:?}`'s `\0`, which reads as an octal escape
/// before a digit).
pub fn quoted(s: &str) -> String {
    format!("\"{}\"", s.escape_default())
}

/// `B(&[item,..])`
fn slice(items: impl Iterator<Item = String>) -> String {
    format!("B(&[{}])", items.collect::<Vec<_>>().join(","))
}

/// A `DeviceType` variant name (`Router`, `EndDevice`, ..; a wrong one fails to compile).
fn device_type(name: &str) -> Result<&str> {
    let ident = name.chars().next().is_some_and(|c| c.is_ascii_uppercase())
        && name.chars().all(|c| c.is_ascii_alphanumeric());
    if ident {
        Ok(name)
    } else {
        Err(format!("type: '{name}' is not a device type"))
    }
}

/// `Some(n)` of an integer field from 0 to `max`.
fn unsigned(v: &Value, key: &str, max: i128) -> Result<String> {
    let n = integer(v, key)?;
    if (0..=max).contains(&i128::from(n)) {
        Ok(format!("Some({n})"))
    } else {
        Err(format!("{key}: {n} is out of range (0 to {max})"))
    }
}

fn integer(v: &Value, key: &str) -> Result<i64> {
    match v {
        Value::Int(n) => Ok(*n),
        _ => Err(format!("{key} is not an integer")),
    }
}

fn string<'a>(v: &'a Value, what: &str) -> Result<&'a str> {
    match v {
        Value::Str(s) => Ok(s),
        _ => Err(format!("{what} is not a string")),
    }
}

fn list<'a>(v: &'a Value, what: &str) -> Result<&'a [Value]> {
    match v {
        Value::Array(items) => Ok(items),
        _ => Err(format!("{what} is not a list")),
    }
}

fn map<'a>(v: &'a Value, what: &str) -> Result<&'a [(String, Value)]> {
    match v {
        Value::Map(fields) => Ok(fields),
        _ => Err(format!("{what} is not a map")),
    }
}

fn field<'a>(fields: &'a [(String, Value)], key: &str) -> Option<&'a Value> {
    fields.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

/// The fields of a map, each key once.
fn unique(fields: &[(String, Value)]) -> Result<&[(String, Value)]> {
    for (i, (key, _)) in fields.iter().enumerate() {
        if fields[..i].iter().any(|(k, _)| k == key) {
            return Err(format!("'{key}' is given twice"));
        }
    }
    Ok(fields)
}
