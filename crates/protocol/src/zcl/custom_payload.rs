//! A custom cluster in herdsman's `ClusterDefinition` shape: read from it
//! ([`CustomCluster::from_herdsman`], native definitions copying herdsman-converters' literal),
//! and published as it (`bridge/definitions`, `zigbee2mqtt-rs print-definition`).

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;
use serde_json::value::RawValue;

use super::clusters::{CustomAttribute, CustomCluster, herdsman_cluster_raw};
use super::commands::Command;

/// A custom cluster as herdsman defines it (`ClusterDefinition`); one named like a cluster of
/// herdsman's table holds that cluster's attributes and commands too (herdsman's
/// `addCustomCluster` merges them).
#[derive(Serialize)]
pub struct CustomClusterPayload<'a> {
    name: &'a str,
    #[serde(rename = "ID")]
    id: u16,
    attributes: BTreeMap<&'a str, Entry<'a, AttributePayload<'a>>>,
    commands: BTreeMap<&'a str, Entry<'a, &'a Command>>,
    #[serde(rename = "commandsResponse")]
    commands_response: BTreeMap<&'a str, Entry<'a, &'a Command>>,
    #[serde(rename = "manufacturerCode", skip_serializing_if = "Option::is_none")]
    manufacturer_code: Option<u16>,
}

/// An attribute or command of a custom cluster: of herdsman's table as it writes it, or the
/// definition's own.
#[derive(Serialize)]
#[serde(untagged)]
enum Entry<'a, T> {
    Table(&'a RawValue),
    Own(T),
}

/// herdsman's `{...existing, ...added}`: the table's entries, those of the custom cluster
/// replacing the ones with their names.
fn merged<'a, T>(
    table: Option<&'a indexmap::IndexMap<&'static str, &'static RawValue>>,
    own: impl IntoIterator<Item = (&'a str, T)>,
) -> BTreeMap<&'a str, Entry<'a, T>> {
    let table = table.into_iter().flatten();
    let mut out: BTreeMap<_, _> = table.map(|(k, v)| (*k, Entry::Table(v))).collect();
    out.extend(own.into_iter().map(|(k, v)| (k, Entry::Own(v))));
    out
}

#[derive(Serialize)]
struct AttributePayload<'a> {
    name: &'a str,
    #[serde(rename = "ID")]
    id: u16,
    #[serde(rename = "type")]
    data_type: u8,
    #[serde(rename = "manufacturerCode", skip_serializing_if = "Option::is_none")]
    manufacturer_code: Option<u16>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    write: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    report: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    scene: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    required: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    min: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max: Option<i64>,
    #[serde(rename = "maxLen", skip_serializing_if = "Option::is_none")]
    max_len: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    default: Option<&'a Json>,
}

/// herdsman's `ClusterDefinition`.
#[derive(Deserialize)]
struct ClusterDefinition {
    name: String,
    #[serde(rename = "ID")]
    id: u16,
    #[serde(rename = "manufacturerCode")]
    manufacturer_code: Option<u16>,
    #[serde(default)]
    attributes: serde_json::Map<String, Json>,
    #[serde(default = "no_commands")]
    commands: Json,
    #[serde(default = "no_commands", rename = "commandsResponse")]
    commands_response: Json,
}

fn no_commands() -> Json {
    Json::Object(serde_json::Map::new())
}

/// herdsman's `ClusterOrRawAttributes` entry of a custom cluster.
#[derive(Deserialize)]
struct AttributeDefinition {
    #[serde(rename = "ID")]
    id: u16,
    #[serde(rename = "type")]
    data_type: u8,
    #[serde(rename = "manufacturerCode")]
    manufacturer_code: Option<u16>,
    #[serde(default)]
    write: bool,
    #[serde(default)]
    report: bool,
    #[serde(default)]
    scene: bool,
    #[serde(default)]
    required: bool,
    min: Option<i64>,
    max: Option<i64>,
    #[serde(rename = "maxLen")]
    max_len: Option<u32>,
    default: Option<Json>,
}

impl CustomCluster {
    /// The cluster herdsman-converters' `deviceAddCustomCluster(name, {..})` declares, from its
    /// literal (`{name, ID, manufacturerCode?, attributes: {name: {ID, type, write?, report?,
    /// scene?, required?, min?, max?, maxLen?, manufacturerCode?, default?}}, commands,
    /// commandsResponse}`), so that `bridge/definitions` publishes it as zigbee2mqtt does.
    ///
    /// # Panics
    /// When `definition` isn't in herdsman's shape: it is copied from herdsman-converters'
    /// source (and every definition is built by the tests).
    #[must_use]
    pub fn from_herdsman(definition: Json) -> Self {
        let def: ClusterDefinition =
            serde_json::from_value(definition).expect("herdsman's ClusterDefinition");
        let attributes = (def.attributes.into_iter())
            .map(|(name, a)| {
                let a: AttributeDefinition =
                    serde_json::from_value(a).expect("herdsman's attribute definition");
                CustomAttribute {
                    id: a.id,
                    name,
                    data_type: a.data_type,
                    manufacturer_code: a.manufacturer_code,
                    write: a.write,
                    report: a.report,
                    scene: a.scene,
                    required: a.required,
                    min: a.min,
                    max: a.max,
                    max_len: a.max_len,
                    default: a.default,
                }
            })
            .collect();
        Self {
            id: def.id,
            name: def.name,
            attributes,
            manufacturer_code: def.manufacturer_code,
            commands: Vec::new(),
            commands_response: Vec::new(),
        }
        .with_commands(def.commands, def.commands_response)
    }

    /// The cluster as herdsman's `Device.customClusters` holds it and `bridge/definitions`
    /// publishes it: one named like a cluster of herdsman's table merged with that cluster.
    pub fn payload(&self) -> CustomClusterPayload<'_> {
        let table = herdsman_cluster_raw(&self.name);
        CustomClusterPayload {
            name: &self.name,
            id: self.id,
            attributes: merged(
                table.map(|t| &t.attributes),
                (self.attributes.iter()).map(|a| (&*a.name, AttributePayload::of(a))),
            ),
            commands: merged(table.map(|t| &t.commands), by_name(&self.commands)),
            commands_response: merged(
                table.map(|t| &t.commands_response),
                by_name(&self.commands_response),
            ),
            manufacturer_code: self.manufacturer_code,
        }
    }
}

/// Commands by name.
fn by_name(list: &[Command]) -> impl Iterator<Item = (&str, &Command)> {
    list.iter().map(|c| (&*c.name, c))
}

impl<'a> AttributePayload<'a> {
    fn of(a: &'a CustomAttribute) -> Self {
        Self {
            name: &a.name,
            id: a.id,
            data_type: a.data_type,
            manufacturer_code: a.manufacturer_code,
            write: a.write,
            report: a.report,
            scene: a.scene,
            required: a.required,
            min: a.min,
            max: a.max,
            max_len: a.max_len,
            default: a.default.as_ref(),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::js::stable_stringify;
    use crate::zcl::{buffalo, dt};

    /// A manufacturer cluster read from herdsman's literal is published as that literal
    /// (herdsman-converters' `addManuSpecificPhilipsCluster`, as zigbee2mqtt's
    /// `bridge/definitions` has it).
    #[test]
    fn herdsman_literal_published_as_it_is() {
        let literal = json!({
            "name": "manuSpecificPhilips",
            "ID": 0xfc00,
            "manufacturerCode": 0x100b,
            "attributes": {
                "config": {"name": "config", "ID": 0x0031, "type": dt::BITMAP16, "write": true},
            },
            "commands": {},
            "commandsResponse": {
                "hueNotification": {"name": "hueNotification", "ID": 0x00, "parameters": [
                    {"name": "button", "type": dt::UINT8, "max": 0xff},
                    {"name": "unknown1", "type": dt::UINT24, "max": 0x00ff_ffff},
                    {"name": "data", "type": buffalo::BUFFER},
                ]},
            },
        });
        let cluster = CustomCluster::from_herdsman(literal.clone());
        let published = serde_json::to_value(cluster.payload()).unwrap();
        // as the bus publishes it: keys sorted, JavaScript numbers (a parameter's `max` is kept
        // as a float)
        assert_eq!(stable_stringify(&published), stable_stringify(&literal));
    }

    /// An attribute's `min`, `max`, `maxLen`, manufacturer code and default are kept.
    #[test]
    fn attribute_fields_are_read() {
        let cluster = CustomCluster::from_herdsman(json!({
            "name": "manuSpecificTuya2", "ID": 0xe002,
            "attributes": {
                "alarmTemperatureMax": {"name": "alarmTemperatureMax", "ID": 0xd00a, "type": dt::INT16,
                                        "write": true, "min": -32768, "max": 32767},
                "label": {"name": "label", "ID": 0x0001, "type": dt::CHAR_STR, "maxLen": 16,
                          "manufacturerCode": 0x1234, "default": "x"},
            },
        }));
        let [temperature, label] = &cluster.attributes[..] else {
            panic!("two attributes")
        };
        assert_eq!(
            (temperature.min, temperature.max, temperature.write),
            (Some(-32768), Some(32767), true)
        );
        assert_eq!(
            (label.max_len, label.manufacturer_code),
            (Some(16), Some(0x1234))
        );
        assert_eq!(label.default, Some(json!("x")));
        assert!(cluster.commands.is_empty() && cluster.commands_response.is_empty());
    }
}
