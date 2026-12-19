//! Generic attribute extends: `m.numeric()`, `m.binary()`, `m.enumLookup()`.

use std::sync::Arc;

use anyhow::Result;
use serde_json::{Value as Json, json};

use crate::REPORT;
use crate::converters::fz;
use crate::exposes::{Expose, access};
use crate::extends::ReportingConfig;
use crate::utils::{assert_number, get_from_lookup};
use crate::{
    Action, Extend, FromZigbee, Meta, Payload, SetMeta, SetResult, ToZigbee, ZclAction, ZclOptions,
    number_json,
};
use protocol::js;

/// Common arguments of `m.numeric()`, `m.binary()` and `m.enumLookup()`.
#[derive(Clone, Debug)]
pub struct AttributeArgs {
    pub name: String,
    pub cluster: String,
    pub attribute: String,
    /// Data type of an attribute given by ID (`attribute: {ID, type}`), for writes
    pub data_type: Option<u8>,
    pub description: String,
    /// `description: [..]`: one description per endpoint of `endpoint_names`
    pub endpoint_descriptions: Option<Vec<String>>,
    pub access: i64,
    pub reporting: Option<ReportingConfig>,
    pub entity_category: Option<String>,
    pub label: Option<String>,
    pub manufacturer_code: Option<u16>,
    /// `zigbeeCommandOptions: {disableDefaultResponse: false}`: the read of `/get` and the
    /// write ask for a default response (`true` is herdsman's default for them)
    pub default_response: bool,
    /// `endpointNames` (`endpointName` of `m.binary`): one expose per endpoint, reports only
    /// from these endpoints (property `<name>_<endpoint>`), configure on each of them.
    pub endpoint_names: Option<Vec<String>>,
    /// `homeassistant`: overrides of the Home Assistant discovery (`expose.withHomeAssistant`);
    /// a list has those of each endpoint of `endpoint_names`
    pub homeassistant: Option<Json>,
}

/// The attribute an extend reads from reports and read responses.
#[derive(Clone)]
struct AttributeKey {
    cluster: String,
    attribute: String,
    manufacturer_code: Option<u16>,
}

impl AttributeKey {
    /// herdsman `getAttributeValue`: the attribute's value in `data`. An attribute given by ID
    /// is also found under the name zigbee-herdsman decodes it with (the device's custom
    /// clusters first, with the extend's manufacturer code).
    fn value<'m>(&self, data: &'m Payload, meta: &Meta) -> Option<&'m Json> {
        if let Some(v) = data.get(&self.attribute) {
            return Some(v);
        }
        let id = self.attribute.parse::<u16>().ok()?;
        let cluster = meta.clusters.resolve_cluster(&self.cluster)?;
        let name = (meta.clusters).find_attribute_name(cluster, id, self.manufacturer_code)?;
        data.get(&name)
    }
}

impl AttributeArgs {
    fn key(&self) -> AttributeKey {
        AttributeKey {
            cluster: self.cluster.clone(),
            attribute: self.attribute.clone(),
            manufacturer_code: self.manufacturer_code,
        }
    }

    /// The required arguments; the others are unset (`..AttributeArgs::new(..)` sets them).
    pub fn new(name: &str, cluster: &str, attribute: &str, description: &str, access: i64) -> Self {
        Self {
            name: name.into(),
            cluster: cluster.into(),
            attribute: attribute.into(),
            data_type: None,
            description: description.into(),
            endpoint_descriptions: None,
            access,
            reporting: None,
            entity_category: None,
            label: None,
            manufacturer_code: None,
            default_response: false,
            endpoint_names: None,
            homeassistant: None,
        }
    }

    /// The extend with the endpoint names applied (or as it is without them).
    fn finish(&self, e: Expose, from_zigbee: Vec<FromZigbee>, to_zigbee: Vec<ToZigbee>) -> Extend {
        let Some(names) = self.endpoint_names.clone() else {
            return Extend {
                exposes: vec![e],
                from_zigbee,
                to_zigbee,
                configure: self.configure(),
                ..Default::default()
            };
        };
        let exposes = names
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let e = e.clone().with_endpoint(n);
                let e = match self.endpoint_descriptions.as_ref().and_then(|d| d.get(i)) {
                    Some(d) => e.with_description(d),
                    None => e,
                };
                match self.homeassistant.as_ref().and_then(|h| h.get(i)) {
                    Some(h) => e.with_homeassistant(h.clone()),
                    None => e,
                }
            })
            .collect();
        let name = self.name.clone();
        let from_zigbee = from_zigbee
            .into_iter()
            .map(|f| {
                let Some(inner) = f.native().cloned() else {
                    return f;
                };
                let (names, name) = (names.clone(), name.clone());
                f.with_convert(move |msg, meta| {
                    let ep = meta.endpoint_name_of(msg)?;
                    if !names.contains(&ep) {
                        return None;
                    }
                    let mut p = inner(msg, meta)?;
                    let v = p.remove(&name)?;
                    p.insert(format!("{name}_{ep}"), v);
                    Some(p)
                })
            })
            .collect();
        Extend {
            exposes,
            from_zigbee,
            to_zigbee,
            configure: self.configure(),
            ..Default::default()
        }
    }

    fn decorate(&self, mut e: Expose) -> Expose {
        e = e.with_description(&self.description);
        if let Some(l) = &self.label {
            e = e.with_label(l);
        }
        if let Some(c) = &self.entity_category {
            e = e.with_category(c);
        }
        if let Some(h) = self.homeassistant.as_ref().filter(|h| !h.is_array()) {
            e = e.with_homeassistant(h.clone());
        }
        e
    }

    fn read(&self) -> Action {
        self.request(
            ZclAction::read(self.cluster.clone(), vec![self.attribute.clone()])
                .manufacturer(self.manufacturer_code),
        )
    }

    /// `request` with the `zigbeeCommandOptions` besides the manufacturer code.
    fn request(&self, request: ZclAction) -> Action {
        if !self.default_response {
            return Action::Zcl(request);
        }
        Action::WithOptions {
            options: ZclOptions {
                default_response: true,
                ..ZclOptions::default()
            },
            action: Box::new(request),
        }
    }

    fn write(&self, value: Json) -> Action {
        self.request(
            ZclAction::write(
                self.cluster.clone(),
                vec![(self.attribute.clone(), self.data_type, value)],
            )
            .manufacturer(self.manufacturer_code),
        )
    }

    /// `setupConfigureForReporting(cluster, attribute, {config, access, endpointNames})`
    fn configure(&self) -> Vec<Action> {
        super::configure_for_reporting(
            &self.cluster,
            &self.attribute,
            self.reporting,
            self.access,
            self.endpoint_names.as_deref(),
        )
        .into_iter()
        .collect()
    }

    /// The converter of the attribute: `set` when the access allows it, and the read.
    fn to_zigbee(
        &self,
        set: impl Fn(&str, &Json, &SetMeta) -> Result<SetResult> + Send + Sync + 'static,
    ) -> Vec<ToZigbee> {
        let mut tz = ToZigbee::new([&self.name]);
        if self.access & access::SET != 0 {
            tz = tz.on_set(set);
        }
        if self.access & access::GET != 0 {
            tz = tz.get_actions(vec![self.read()]);
        }
        vec![tz]
    }
}

/// `scale` of `m.numeric()`.
#[derive(Clone, Debug)]
pub enum Scale {
    /// A number: reports are divided by it, written values multiplied (and rounded).
    Factor(f64),
    /// A function, `scale(value, "from")` of reports; only for read-only numerics
    /// (`m.illuminance()`'s `luxScale`), its `"to"` side isn't ported.
    From(fn(f64) -> f64),
    /// A function written in the script, `|v, meta| ..`, as [`From`](Self::From); `()` publishes
    /// nothing.
    Script(crate::ScriptClosure),
    /// Both sides of `scale(value, direction)` written in the script, `#{ from: |v, meta| ..,
    /// to: |v, meta| .. }`: `to` gives the written value (it may `throw`, as herdsman's asserts).
    Scripts {
        from: crate::ScriptClosure,
        to: crate::ScriptClosure,
    },
}

/// Numeric specifics of `m.numeric()`.
#[derive(Clone, Debug, Default)]
pub struct NumericArgs {
    pub unit: Option<String>,
    pub value_min: Option<Json>,
    pub value_max: Option<Json>,
    pub value_step: Option<Json>,
    pub scale: Option<Scale>,
    pub precision: Option<u32>,
}

/// `m.numeric()`
pub fn numeric(a: AttributeArgs, n: NumericArgs) -> Extend {
    let mut e = a.decorate(Expose::numeric(&a.name, a.access));
    if let Some(u) = &n.unit {
        e = e.with_unit(u);
    }
    if let Some(v) = &n.value_min {
        e = e.with_value_min(v.clone());
    }
    if let Some(v) = &n.value_max {
        e = e.with_value_max(v.clone());
    }
    if let Some(v) = &n.value_step {
        e = e.with_value_step(v.clone());
    }
    let (name, attribute, precision) = (a.name.clone(), a.key(), n.precision);
    let scale = n.scale.clone();
    let from_zigbee = vec![fz(
        &a.cluster,
        REPORT,
        vec![],
        Arc::new(move |msg, meta| {
            let mut v = attribute.value(&msg.data, meta)?.as_f64()?;
            match &scale {
                Some(Scale::Factor(s)) => v /= s,
                Some(Scale::From(f)) => v = f(v),
                Some(Scale::Script(f) | Scale::Scripts { from: f, .. }) => {
                    match f.call_value(&number_json(v), meta) {
                        Ok(scaled) => v = js::number(&scaled?),
                        Err(e) => {
                            tracing::error!("{}: {name}: {e:#}", meta.device.ieee_addr);
                            return None;
                        }
                    }
                }
                None => {}
            }
            if let Some(p) = precision {
                v = crate::precision_round(v, p);
            }
            Some(Payload::from_iter([(name.clone(), number_json(v))]))
        }),
    )];
    let w = a.clone();
    let to_zigbee = a.to_zigbee(move |key, value, set| {
        let v = assert_number(value, Some(key))?;
        let mut payload = match &n.scale {
            Some(Scale::Factor(s)) => js::math_round(v * s),
            Some(Scale::Scripts { to, .. }) => match to.call_value_to(&number_json(v), set)? {
                crate::script::ScriptTo::Value(j) => js::number(&j),
                _ => anyhow::bail!("'{key}': the scale's 'to' must return a number"),
            },
            Some(Scale::From(_) | Scale::Script(_)) | None => v,
        };
        if let Some(p) = precision {
            payload = crate::precision_round(payload, p);
        }
        Ok(SetResult {
            actions: vec![w.write(number_json(payload))],
            state: Payload::from_iter([(key.to_string(), value.clone())]),
        })
    });
    a.finish(e, from_zigbee, to_zigbee)
}

/// `m.binary()`: `value_on` / `value_off` are `(state value, attribute value)`.
pub fn binary(a: AttributeArgs, value_on: (Json, Json), value_off: (Json, Json)) -> Extend {
    let e = a.decorate(Expose::binary(
        &a.name,
        a.access,
        value_on.0.clone(),
        value_off.0.clone(),
    ));
    let (name, attribute) = (a.name.clone(), a.key());
    let (on, off) = (value_on.clone(), value_off.clone());
    let from_zigbee = vec![fz(
        &a.cluster,
        REPORT,
        vec![],
        Arc::new(move |msg, meta| {
            let v = attribute.value(&msg.data, meta)?;
            let state = if js::strict_eq(v, &on.1) {
                on.0.clone()
            } else {
                off.0.clone()
            };
            Some(Payload::from_iter([(name.clone(), state)]))
        }),
    )];
    let w = a.clone();
    let to_zigbee = a.to_zigbee(move |key, value, _| {
        let payload = if js::strict_eq(value, &value_on.0) {
            value_on.1.clone()
        } else {
            value_off.1.clone()
        };
        Ok(SetResult {
            actions: vec![w.write(payload)],
            state: Payload::from_iter([(key.to_string(), value.clone())]),
        })
    });
    a.finish(e, from_zigbee, to_zigbee)
}

/// `m.enumLookup()`
pub fn enum_lookup(a: AttributeArgs, lookup_table: Vec<(String, Json)>) -> Extend {
    let values = lookup_table.iter().map(|(k, _)| json!(k)).collect();
    let e = a.decorate(Expose::enumeration(&a.name, a.access, values));
    let (name, attribute, table_fz) = (a.name.clone(), a.key(), lookup_table.clone());
    let from_zigbee = vec![fz(
        &a.cluster,
        REPORT,
        vec![],
        Arc::new(move |msg, meta| {
            let v = attribute.value(&msg.data, meta)?;
            match table_fz.iter().find(|(_, tv)| js::strict_eq(tv, v)) {
                Some((k, _)) => Some(Payload::from_iter([(name.clone(), json!(k))])),
                None => {
                    tracing::debug!("{name}: unexpected value {v}");
                    None
                }
            }
        }),
    )];
    let w = a.clone();
    let to_zigbee = a.to_zigbee(move |key, value, _| {
        let payload = get_from_lookup(value, &lookup_table)?.clone();
        Ok(SetResult {
            actions: vec![w.write(payload)],
            state: Payload::from_iter([(key.to_string(), value.clone())]),
        })
    });
    a.finish(e, from_zigbee, to_zigbee)
}

/// `m.text()`: a string attribute. herdsman's setter calls `validate(value)` (a script closure
/// `|value, meta|` that throws when the value is invalid), then writes the value; without a
/// `validate` the set fails, as in herdsman.
pub fn text(a: AttributeArgs, validate: Option<crate::ScriptClosure>) -> Extend {
    let e = a.decorate(Expose::text(&a.name, a.access));
    let (name, attribute) = (a.name.clone(), a.key());
    let from_zigbee = vec![fz(
        &a.cluster,
        REPORT,
        vec![],
        Arc::new(move |msg, meta| {
            let v = attribute.value(&msg.data, meta)?;
            Some(Payload::from_iter([(name.clone(), v.clone())]))
        }),
    )];
    let w = a.clone();
    let to_zigbee = a.to_zigbee(move |key, value, set| {
        let Some(validate) = &validate else {
            anyhow::bail!("validate is not a function");
        };
        validate.call_value(value, &set.meta)?;
        Ok(SetResult {
            actions: vec![w.write(value.clone())],
            state: Payload::from_iter([(key.to_string(), value.clone())]),
        })
    });
    a.finish(e, from_zigbee, to_zigbee)
}
