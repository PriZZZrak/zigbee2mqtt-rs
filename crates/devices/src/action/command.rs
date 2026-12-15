//! Cluster specific commands: [`ZclCommand`] and its key and payload.

use serde_json::{Map, Value as Json};

use anyhow::Result;
use protocol::zcl::Clusters;
use protocol::zcl::specific::ClusterCommand;

/// A cluster specific ZCL command (herdsman `endpoint.command(..)`); global commands are
/// `ZclAction::Read` / `Write` / ...
///
/// A command given by name, or with its parameters, is looked up and encoded when it is sent,
/// with the custom clusters of the device's definition (herdsman's `Zcl.Frame.create(..,
/// device.customClusters)`): `resolve_command` in the core.
#[derive(Debug, Clone, PartialEq)]
pub struct ZclCommand {
    pub endpoint: Option<u8>,
    pub cluster: String,
    pub command: CommandKey,
    pub payload: CommandPayload,
    pub manufacturer_code: Option<u16>,
    /// herdsman's `disableResponse`: not waited for.
    pub disable_response: bool,
    /// herdsman's `disableDefaultResponse: true`: the device is asked not to send a default
    /// response, so only a command with a response command of its own is waited for. Without it
    /// herdsman's default applies: set for a command with a response command, else not.
    pub disable_default_response: bool,
}

/// A command of a cluster: its ID, or its name (herdsman's `commandKey`).
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(untagged)]
pub enum CommandKey {
    Id(u8),
    Name(String),
}

impl CommandKey {
    /// A command given as JSON: a number is an ID, anything else a name (as JavaScript writes
    /// it in herdsman's error).
    pub fn of_json(key: &Json) -> Self {
        match key {
            Json::Number(n) => match n.as_u64().and_then(|id| u8::try_from(id).ok()) {
                Some(id) => Self::Id(id),
                None => Self::Name(n.to_string()),
            },
            Json::String(name) => Self::Name(name.clone()),
            other => Self::Name(other.to_string()),
        }
    }

    /// The key as herdsman's lookups take it: a number or a name.
    pub fn to_json(&self) -> Json {
        match self {
            Self::Id(id) => Json::from(*id),
            Self::Name(name) => Json::from(name.as_str()),
        }
    }
}

/// The payload of a command: already encoded, or the command's parameters, encoded with its
/// definition when it is sent.
#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(untagged)]
pub enum CommandPayload {
    Bytes(Vec<u8>),
    Params(Map<String, Json>),
}

impl ZclCommand {
    /// A cluster specific command with its payload already encoded.
    pub fn new(cluster: impl Into<String>, command: u8, payload: Vec<u8>) -> Self {
        Self::with(
            cluster,
            CommandKey::Id(command),
            CommandPayload::Bytes(payload),
        )
    }

    /// herdsman `endpoint.command(cluster, command, payload)`: a command by name (or ID) with
    /// its parameters, encoded when it is sent.
    pub fn named(
        cluster: impl Into<String>,
        command: CommandKey,
        params: Map<String, Json>,
    ) -> Self {
        Self::with(cluster, command, CommandPayload::Params(params))
    }

    pub fn with(cluster: impl Into<String>, command: CommandKey, payload: CommandPayload) -> Self {
        Self {
            endpoint: None,
            cluster: cluster.into(),
            command,
            payload,
            manufacturer_code: None,
            disable_response: false,
            disable_default_response: false,
        }
    }

    /// A command of herdsman's cluster table (`zcl::specific`).
    pub fn cluster_command<C: ClusterCommand>(command: &C) -> Self {
        Self::new(C::CLUSTER, C::ID, command.payload())
    }

    /// The command's ID, when it is given by ID.
    pub fn id(&self) -> Option<u8> {
        match self.command {
            CommandKey::Id(id) => Some(id),
            CommandKey::Name(_) => None,
        }
    }

    /// The encoded payload, when it is given encoded.
    pub fn bytes(&self) -> Option<&[u8]> {
        self.payload.as_bytes()
    }

    /// The command's ID, its encoded payload and its response command (herdsman
    /// `command.response`), with `clusters` (the device's, custom clusters first) for the
    /// cluster `cluster_id`: herdsman's `Zcl.Frame.create(..)`. A command given by ID with its
    /// bytes needs no definition; one found still gives its response command.
    pub fn encode(
        &self,
        clusters: &Clusters<'_>,
        cluster_id: u16,
    ) -> Result<(u8, Vec<u8>, Option<u8>)> {
        let found = clusters.find_command(&self.cluster, cluster_id, &self.command.to_json());
        if let (Some(id), CommandPayload::Bytes(bytes)) = (self.id(), &self.payload) {
            return Ok((id, bytes.clone(), found.ok().and_then(|d| d.response)));
        }
        let def = found?;
        let payload = match &self.payload {
            CommandPayload::Bytes(bytes) => bytes.clone(),
            CommandPayload::Params(params) => def.encode(params)?,
        };
        Ok((def.id, payload, def.response))
    }
}

impl CommandPayload {
    /// The encoded payload, when it is given encoded.
    pub fn as_bytes(&self) -> Option<&[u8]> {
        match self {
            Self::Bytes(b) => Some(b),
            Self::Params(_) => None,
        }
    }
}

impl std::fmt::Display for CommandKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Id(id) => write!(f, "{id}"),
            Self::Name(name) => f.write_str(name),
        }
    }
}

/// A command given by this ID.
impl PartialEq<u8> for CommandKey {
    fn eq(&self, id: &u8) -> bool {
        *self == Self::Id(*id)
    }
}

/// A payload given as these bytes.
impl<const N: usize> PartialEq<[u8; N]> for CommandPayload {
    fn eq(&self, bytes: &[u8; N]) -> bool {
        self.as_bytes() == Some(bytes)
    }
}

/// A payload given as these bytes.
impl PartialEq<[u8]> for CommandPayload {
    fn eq(&self, bytes: &[u8]) -> bool {
        self.as_bytes() == Some(bytes)
    }
}

/// A payload given as these bytes.
impl PartialEq<Vec<u8>> for CommandPayload {
    fn eq(&self, bytes: &Vec<u8>) -> bool {
        self.as_bytes() == Some(bytes.as_slice())
    }
}
