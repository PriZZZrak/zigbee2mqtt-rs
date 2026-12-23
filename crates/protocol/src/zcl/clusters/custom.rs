//! herdsman-converters' custom clusters (`deviceAddCustomCluster`): the clusters and attributes
//! one definition adds to herdsman's table.

use serde_json::Value as Json;

use super::super::commands::Command;
use super::super::restrictions::{AttributeRules, Bounds, Restrictions};

/// An attribute added by herdsman-converters `deviceAddCustomCluster`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CustomAttribute {
    pub id: u16,
    pub name: String,
    pub data_type: u8,
    pub manufacturer_code: Option<u16>,
    /// herdsman's `write`: the attribute may be written by name (shown in `bridge/definitions`,
    /// checked by [`AttributeRules::process_write`])
    pub write: bool,
    /// herdsman's `report`, `scene` and `required` flags (shown in `bridge/definitions`)
    pub report: bool,
    pub scene: bool,
    pub required: bool,
    /// herdsman's `min` / `max` of the value (shown in `bridge/definitions`, checked on writes)
    pub min: Option<i64>,
    pub max: Option<i64>,
    /// herdsman's `maxLen` of a string value (shown in `bridge/devices`)
    pub max_len: Option<u32>,
    /// herdsman's `default`: the answer to a device reading the attribute of genBasic from
    /// the coordinator (`Device.onZclData`)
    pub default: Option<Json>,
}

impl CustomAttribute {
    /// A read only attribute without a manufacturer code or bounds.
    pub fn new(id: u16, name: &str, data_type: u8) -> Self {
        Self {
            id,
            name: name.into(),
            data_type,
            ..Self::default()
        }
    }

    /// What herdsman checks before writing or reading it.
    #[expect(
        clippy::cast_precision_loss,
        reason = "herdsman's bounds are JavaScript numbers"
    )]
    pub(crate) fn rules(&self) -> AttributeRules {
        AttributeRules {
            id: self.id,
            name: self.name.clone(),
            data_type: self.data_type,
            write: self.write,
            read: None,
            default: self.default.clone().map(Box::new),
            restrictions: Restrictions::new(Bounds {
                min: self.min.map(|m| m as f64),
                max: self.max.map(|m| m as f64),
                max_len: self.max_len.and_then(|l| usize::try_from(l).ok()),
                ..Bounds::default()
            }),
        }
    }

    /// herdsman's `write: true`, with its `max` when given.
    #[must_use]
    pub fn writable(mut self, max: Option<i64>) -> Self {
        self.write = true;
        self.max = max;
        self
    }
}

/// herdsman-converters `deviceAddCustomCluster`: a manufacturer cluster, or extra attributes of a
/// standard cluster (same name), known only to the devices of one definition.
#[derive(Clone, Debug, PartialEq)]
pub struct CustomCluster {
    pub id: u16,
    pub name: String,
    pub attributes: Vec<CustomAttribute>,
    /// The cluster's `manufacturerCode`: the default of requests to it whose attributes carry
    /// none (and of its commands).
    pub manufacturer_code: Option<u16>,
    /// Client to server commands (herdsman `commands`); a cluster named like one of herdsman's
    /// table adds them to the table's.
    pub commands: Vec<Command>,
    /// Server to client commands (herdsman `commandsResponse`).
    pub commands_response: Vec<Command>,
}

impl CustomCluster {
    /// A cluster whose attributes `(id, name, data type)` all carry `manufacturer_code`.
    pub fn new(
        id: u16,
        name: &str,
        attributes: &[(u16, &str, u8)],
        manufacturer_code: Option<u16>,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            attributes: attributes
                .iter()
                .map(|(id, name, data_type)| CustomAttribute {
                    manufacturer_code,
                    ..CustomAttribute::new(*id, name, *data_type)
                })
                .collect(),
            manufacturer_code: None,
            commands: vec![],
            commands_response: vec![],
        }
    }

    /// herdsman's `commands` and `commandsResponse`, as herdsman-converters writes them
    /// (`{name: {name, ID, parameters, response?}}`).
    ///
    /// # Panics
    /// When they aren't in herdsman's shape: they are copied from herdsman-converters' source.
    #[must_use]
    pub fn with_commands(mut self, commands: Json, commands_response: Json) -> Self {
        self.commands = Command::parse_all(commands).expect("herdsman's commands");
        self.commands_response =
            Command::parse_all(commands_response).expect("herdsman's commandsResponse");
        self
    }

    /// The cluster's own `manufacturerCode`.
    #[must_use]
    pub fn manufacturer(mut self, code: u16) -> Self {
        self.manufacturer_code = Some(code);
        self
    }
}
