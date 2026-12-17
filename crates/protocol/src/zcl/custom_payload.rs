//! A custom cluster as `bridge/definitions` publishes it (herdsman `ClusterDefinition`), for
//! the bridge and `zigbee2mqtt-rs print-definition`.

use std::collections::BTreeMap;

use serde::Serialize;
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
    #[serde(skip_serializing_if = "Option::is_none")]
    min: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max: Option<i64>,
    #[serde(rename = "maxLen", skip_serializing_if = "Option::is_none")]
    max_len: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    default: Option<&'a Json>,
}

impl CustomCluster {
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
            min: a.min,
            max: a.max,
            max_len: a.max_len,
            default: a.default.as_ref(),
        }
    }
}
