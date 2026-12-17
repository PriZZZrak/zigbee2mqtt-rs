//! `bridge/request/action` (zigbee2mqtt `action`): herdsman-converters' `ACTIONS`. `raw` sends
//! a ZCL frame (herdsman `sendRaw`), also as an inter-PAN frame; `philips_hue_factory_reset` resets Hue bulbs by their
//! serial numbers through Touchlink ([`zigbee::Zigbee::touchlink_hue_reset`]).

use std::time::Duration;

use anyhow::{anyhow, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::Result;
use super::payload::parse;
use super::router::Request;
use crate::Bridge;
use crate::error::ApiError;
use protocol::js;
use protocol::types::Ieee;
use zigbee::{InterPanReply, RawDestination, RawReply, RawZcl, ZclReply};

/// herdsman `ZSpec.HA_ENDPOINT` / `HA_PROFILE_ID`, the defaults of `sendRaw`.
const HA_ENDPOINT: u8 = 1;
const HA_PROFILE_ID: u16 = 0x0104;
/// herdsman `ZSpec.BROADCAST_MIN`: network addresses from here on are broadcasts.
const BROADCAST_MIN: u16 = 0xfff8;
/// herdsman `sendRaw`'s default `timeout` (ms).
const RAW_TIMEOUT_MS: u64 = 10_000;

/// `bridge/request/action`: `{action, params}`.
#[derive(Deserialize)]
pub(super) struct Action {
    action: String,
    #[serde(default)]
    params: Json,
}

/// herdsman-converters `ACTIONS.raw` parameters (snake case of herdsman's `RawPayload`).
#[derive(Deserialize)]
struct RawParams {
    ieee_address: Option<String>,
    network_address: Option<u16>,
    group_id: Option<u16>,
    dst_endpoint: Option<u8>,
    #[serde(default = "ha_endpoint")]
    src_endpoint: u8,
    #[serde(default)]
    interpan: bool,
    #[serde(default = "ha_profile")]
    profile_id: u16,
    cluster_key: Option<Json>,
    zcl: Option<RawZclParams>,
    #[serde(default)]
    disable_response: bool,
    /// ms; only inter-PAN broadcasts wait this long here
    timeout: Option<u64>,
}

#[derive(Deserialize)]
struct RawZclParams {
    frame_type: Option<u8>,
    direction: Option<u8>,
    #[serde(default)]
    disable_default_response: bool,
    manufacturer_code: Option<u16>,
    tsn: Option<u8>,
    command_key: Json,
    #[serde(default)]
    payload: Json,
}

/// herdsman-converters `ACTIONS.philips_hue_factory_reset` parameters, read as JavaScript does.
#[derive(Deserialize, Default)]
struct HueResetParams {
    /// `0x` and 16 hex digits; none (or any falsy value): the network's
    #[serde(default)]
    extended_pan_id: Json,
    /// the 6 hex digits printed on each bulb
    #[serde(default)]
    serial_numbers: Json,
}

impl HueResetParams {
    /// herdsman-converters' asserts, in their order; `network` is the network's extended PAN
    /// ID (`0x` and 16 hex digits).
    fn parse(&self, network: &str) -> Result<(u64, Vec<u32>)> {
        let extended_pan_id = if js::truthy(&self.extended_pan_id) {
            self.extended_pan_id.as_str()
        } else {
            Some(network)
        };
        let extended_pan_id = extended_pan_id
            .and_then(|id| hex_digits(id.strip_prefix("0x")?, 16))
            .ok_or(ApiError::HueResetExtendedPanId)?;
        let serials = (self.serial_numbers.as_array())
            .filter(|serials| !serials.is_empty())
            .and_then(|serials| {
                let serial = |s: &Json| u32::try_from(hex_digits(s.as_str()?, 6)?).ok();
                serials.iter().map(serial).collect::<Option<Vec<_>>>()
            })
            .ok_or(ApiError::HueResetSerialNumbers)?;
        Ok((extended_pan_id, serials))
    }
}

/// `/^[a-f0-9]{len}$/i`, as a number.
fn hex_digits(text: &str, len: usize) -> Option<u64> {
    let hex = text.len() == len && text.bytes().all(|b| b.is_ascii_hexdigit());
    hex.then(|| u64::from_str_radix(text, 16).ok()).flatten()
}

fn ha_endpoint() -> u8 {
    HA_ENDPOINT
}

fn ha_profile() -> u16 {
    HA_PROFILE_ID
}

impl RawParams {
    /// herdsman `sendRaw`'s checks, for the ZCL frames sent here.
    fn into_raw(self) -> anyhow::Result<RawZcl> {
        if self.profile_id == 0 {
            bail!("Raw ZDO requests are not supported");
        }
        if self.interpan {
            return self.into_inter_pan();
        }
        let zcl = self.zcl.ok_or_else(|| anyhow!("Missing 'zcl'"))?;
        let cluster = self
            .cluster_key
            .ok_or_else(|| anyhow!("Missing 'cluster_key'"))?;
        let (Some(frame_type), Some(direction)) = (zcl.frame_type, zcl.direction) else {
            bail!("Missing 'zcl.frame_type' or 'zcl.direction'");
        };
        let destination = match self.group_id {
            Some(group) => RawDestination::Group(group),
            None => {
                let endpoint = self
                    .dst_endpoint
                    .filter(|e| *e >= 1)
                    .ok_or_else(|| anyhow!("Missing 'dst_endpoint'"))?;
                let nwk = self
                    .network_address
                    .ok_or_else(|| anyhow!("Missing 'network_address'"))?;
                if nwk >= BROADCAST_MIN {
                    bail!("Raw broadcasts are not supported");
                }
                if self.ieee_address.is_none() {
                    bail!("Missing 'ieee_address'");
                }
                RawDestination::Endpoint { nwk, endpoint }
            }
        };
        Ok(RawZcl {
            destination,
            src_endpoint: self.src_endpoint,
            profile: self.profile_id,
            cluster,
            cluster_specific: frame_type == 1,
            server_to_client: direction == 1,
            disable_default_response: zcl.disable_default_response,
            manufacturer_code: zcl.manufacturer_code,
            tsn: zcl.tsn,
            command: zcl.command_key,
            payload: zcl.payload,
            disable_response: self.disable_response,
        })
    }
}

impl RawParams {
    /// herdsman `sendRaw` with `interPan`: its asserts, then a cluster specific command of
    /// `cluster_key` (default `touchlink`), client to server, sequence number 0, no default
    /// response, to `ieee_address` or broadcast.
    fn into_inter_pan(self) -> anyhow::Result<RawZcl> {
        let zcl = self.zcl.ok_or_else(|| anyhow!("Missing 'zcl'"))?;
        if !js::truthy(&zcl.command_key) || !js::truthy(&zcl.payload) {
            bail!("Missing 'zcl.command_key' or 'zcl.payload'");
        }
        if zcl.frame_type.is_some() || zcl.direction.is_some() {
            bail!("An inter-PAN frame has no 'zcl.frame_type' or 'zcl.direction'");
        }
        let to = match &self.ieee_address {
            Some(ieee) => {
                Some(Ieee::parse_exact(ieee).ok_or_else(|| anyhow!("Invalid 'ieee_address'"))?)
            }
            None => None,
        };
        let timeout = Duration::from_millis(self.timeout.unwrap_or(RAW_TIMEOUT_MS));
        Ok(RawZcl {
            destination: RawDestination::InterPan { to, timeout },
            src_endpoint: self.src_endpoint,
            profile: self.profile_id,
            cluster: self.cluster_key.unwrap_or_else(|| Json::from("touchlink")),
            cluster_specific: true,
            server_to_client: false,
            disable_default_response: true,
            manufacturer_code: zcl.manufacturer_code,
            tsn: Some(0),
            command: zcl.command_key,
            payload: zcl.payload,
            disable_response: self.disable_response,
        })
    }
}

/// The response as herdsman's adapters hand it over (`ZclPayload`, the EmberZNet adapter's key
/// order), with Node's JSON of a `Buffer` as `data`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct ZclPayload {
    #[serde(rename = "clusterID")]
    cluster_id: u16,
    header: ZclHeader,
    address: Address,
    data: NodeBuffer,
    endpoint: u8,
    linkquality: u8,
    #[serde(rename = "groupID")]
    group_id: u16,
    was_broadcast: bool,
    destination_endpoint: u8,
}

/// A network address, or the IEEE address of an inter-PAN frame (`0x..`).
#[derive(Serialize)]
#[serde(untagged)]
enum Address {
    Nwk(u16),
    Ieee(Ieee),
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ZclHeader {
    frame_control: FrameControl,
    #[serde(skip_serializing_if = "Option::is_none")]
    manufacturer_code: Option<u16>,
    transaction_sequence_number: u8,
    command_identifier: u8,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FrameControl {
    frame_type: u8,
    manufacturer_specific: bool,
    direction: u8,
    disable_default_response: bool,
    reserved_bits: u8,
}

/// Node's `Buffer.toJSON()`: `{"type": "Buffer", "data": [..]}`.
#[derive(Serialize)]
struct NodeBuffer {
    #[serde(rename = "type")]
    kind: &'static str,
    data: Vec<u8>,
}

impl From<&protocol::zcl::Frame> for ZclHeader {
    fn from(frame: &protocol::zcl::Frame) -> Self {
        let h = &frame.header;
        Self {
            frame_control: FrameControl {
                frame_type: u8::from(h.cluster_specific),
                manufacturer_specific: h.manufacturer_code.is_some(),
                direction: u8::from(h.server_to_client),
                disable_default_response: h.disable_default_response,
                reserved_bits: 0,
            },
            manufacturer_code: h.manufacturer_code,
            transaction_sequence_number: h.seq,
            command_identifier: h.command,
        }
    }
}

impl From<&ZclReply> for ZclPayload {
    fn from(reply: &ZclReply) -> Self {
        Self {
            cluster_id: reply.cluster,
            header: ZclHeader::from(&reply.frame),
            address: Address::Nwk(reply.nwk),
            data: NodeBuffer::of(&reply.frame),
            endpoint: reply.endpoint,
            linkquality: reply.lqi,
            group_id: reply.group,
            was_broadcast: false,
            destination_endpoint: HA_ENDPOINT,
        }
    }
}

/// herdsman's ember adapter (`onTouchlinkMessage`): from the IEEE address, endpoints 1 ("not
/// sent over-the-air"), always a broadcast.
impl From<&InterPanReply> for ZclPayload {
    fn from(reply: &InterPanReply) -> Self {
        Self {
            cluster_id: reply.cluster,
            header: ZclHeader::from(&reply.frame),
            address: Address::Ieee(reply.source),
            data: NodeBuffer::of(&reply.frame),
            endpoint: HA_ENDPOINT,
            linkquality: reply.lqi,
            group_id: 0,
            was_broadcast: true,
            destination_endpoint: HA_ENDPOINT,
        }
    }
}

impl From<&RawReply> for ZclPayload {
    fn from(reply: &RawReply) -> Self {
        match reply {
            RawReply::Zcl(reply) => reply.into(),
            RawReply::InterPan(reply) => reply.into(),
        }
    }
}

impl NodeBuffer {
    fn of(frame: &protocol::zcl::Frame) -> Self {
        Self {
            kind: "Buffer",
            data: frame.encode(),
        }
    }
}

/// The action's result is the response data (none for a frame without a response).
impl Request for Action {
    type Response = Option<ZclPayload>;

    async fn handle(self, b: &Bridge) -> Result<Option<ZclPayload>> {
        match self.action.as_str() {
            "raw" => {
                let raw: RawParams = parse(&self.params)?;
                let reply = b.app.zigbee().send_raw_zcl(&raw.into_raw()?).await?;
                Ok(reply.as_ref().map(ZclPayload::from))
            }
            "philips_hue_factory_reset" => {
                let params: HueResetParams = parse(&self.params).unwrap_or_default();
                let zigbee = b.app.zigbee();
                let (extended_pan_id, serials) = params.parse(&zigbee.network().extended_pan_id)?;
                zigbee
                    .touchlink_hue_reset(extended_pan_id, &serials)
                    .await?;
                Ok(None)
            }
            _ => Err(ApiError::InvalidAction),
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use protocol::zcl::{Frame, Header};

    #[test]
    fn raw_params_to_frame() {
        let raw: RawParams = parse(&json!({
            "ieee_address": "0x00124b0000000002", "network_address": 4660, "dst_endpoint": 1,
            "cluster_key": "genOnOff",
            "zcl": {"frame_type": 1, "direction": 0, "command_key": "toggle", "payload": {}},
        }))
        .unwrap();
        let raw = raw.into_raw().unwrap();
        assert_eq!(
            raw.destination,
            RawDestination::Endpoint {
                nwk: 4660,
                endpoint: 1
            }
        );
        assert!(raw.cluster_specific && !raw.server_to_client);
        assert_eq!((raw.src_endpoint, raw.profile), (1, 0x0104));

        let group: RawParams = parse(&json!({"group_id": 3, "cluster_key": 6,
            "zcl": {"frame_type": 1, "direction": 0, "command_key": 0}}))
        .unwrap();
        assert_eq!(
            group.into_raw().unwrap().destination,
            RawDestination::Group(3)
        );

        let error = |p: Json| {
            let raw: RawParams = parse(&p).unwrap();
            raw.into_raw().unwrap_err().to_string()
        };
        assert_eq!(
            error(json!({"profile_id": 0, "cluster_key": 2, "zdo_params": [0]})),
            "Raw ZDO requests are not supported"
        );
        assert_eq!(
            error(
                json!({"network_address": 0xfffd, "dst_endpoint": 1, "cluster_key": 6,
                "zcl": {"frame_type": 1, "direction": 0, "command_key": "on"}})
            ),
            "Raw broadcasts are not supported"
        );
    }

    #[test]
    fn hue_reset_params_like_herdsman_converters() {
        let network = "0xdddddddddddddddd";
        let parse = |p: Json| {
            let params: HueResetParams = parse(&p).unwrap_or_default();
            params.parse(network)
        };
        let ok = parse(json!({"serial_numbers": ["12345A", "abcdef"]})).unwrap();
        assert_eq!(ok, (0xdddd_dddd_dddd_dddd, vec![0x0012_345a, 0x00ab_cdef]));
        let given = json!({"extended_pan_id": "0x00000000000000AB", "serial_numbers": ["000001"]});
        assert_eq!(parse(given).unwrap(), (0xab, vec![1]));
        // a falsy extended PAN ID is the network's
        let falsy = json!({"extended_pan_id": "", "serial_numbers": ["000001"]});
        assert_eq!(parse(falsy).unwrap().0, 0xdddd_dddd_dddd_dddd);

        for bad in [
            json!({"extended_pan_id": "0xdd", "serial_numbers": ["000001"]}),
            json!({"extended_pan_id": 5, "serial_numbers": ["000001"]}),
            json!({"extended_pan_id": "dddddddddddddddd", "serial_numbers": ["000001"]}),
        ] {
            assert!(matches!(parse(bad), Err(ApiError::HueResetExtendedPanId)));
        }
        for bad in [
            json!({}),
            json!({"serial_numbers": []}),
            json!({"serial_numbers": ["12345"]}),
            json!({"serial_numbers": ["12345g"]}),
            json!({"serial_numbers": [123456]}),
            json!({"serial_numbers": "123456"}),
            json!("123456"),
        ] {
            assert!(
                matches!(parse(bad.clone()), Err(ApiError::HueResetSerialNumbers)),
                "{bad}"
            );
        }
    }

    #[test]
    fn raw_inter_pan_params_like_herdsman() {
        let raw: RawParams = parse(&json!({
            "interpan": true, "ieee_address": "0x0017880100000000", "timeout": 500,
            "zcl": {"command_key": "identifyRequest", "payload": {"transactionID": 1, "duration": 5}},
        }))
        .unwrap();
        let raw = raw.into_raw().unwrap();
        assert_eq!(
            raw.destination,
            RawDestination::InterPan {
                to: Some(Ieee(0x0017_8801_0000_0000)),
                timeout: Duration::from_millis(500)
            }
        );
        assert_eq!(raw.cluster, json!("touchlink"));
        assert!(raw.cluster_specific && raw.disable_default_response && !raw.server_to_client);
        assert_eq!(raw.tsn, Some(0));

        let error = |p: Json| {
            let raw: RawParams = parse(&p).unwrap();
            raw.into_raw().unwrap_err().to_string()
        };
        assert_eq!(
            error(json!({"interpan": true, "zcl": {"command_key": "scanRequest"}})),
            "Missing 'zcl.command_key' or 'zcl.payload'"
        );
        assert_eq!(
            error(
                json!({"interpan": true, "zcl": {"frame_type": 1, "command_key": "scanRequest", "payload": {}}})
            ),
            "An inter-PAN frame has no 'zcl.frame_type' or 'zcl.direction'"
        );
    }

    /// herdsman's ember adapter's `ZclPayload` of an inter-PAN frame: the IEEE address.
    #[test]
    fn inter_pan_reply_like_herdsman_zcl_payload() {
        let reply = InterPanReply {
            frame: Frame {
                header: Header {
                    cluster_specific: true,
                    manufacturer_code: None,
                    server_to_client: true,
                    disable_default_response: true,
                    seq: 0,
                    command: 0x01,
                },
                payload: vec![1, 0, 0, 0],
            },
            source: Ieee(0x0017_8801_0000_000a),
            cluster: 0x1000,
            lqi: 200,
        };
        assert_eq!(
            serde_json::to_string(&ZclPayload::from(&reply)).unwrap(),
            r#"{"clusterID":4096,"header":{"frameControl":{"frameType":1,"manufacturerSpecific":false,"direction":1,"disableDefaultResponse":true,"reservedBits":0},"transactionSequenceNumber":0,"commandIdentifier":1},"address":"0x001788010000000a","data":{"type":"Buffer","data":[25,0,1,1,0,0,0]},"endpoint":1,"linkquality":200,"groupID":0,"wasBroadcast":true,"destinationEndpoint":1}"#
        );
    }

    /// Node's `JSON.stringify` of herdsman's `ZclPayload` for a default response.
    #[test]
    fn reply_like_herdsman_zcl_payload() {
        let reply = ZclReply {
            frame: Frame {
                header: Header {
                    cluster_specific: false,
                    manufacturer_code: None,
                    server_to_client: true,
                    disable_default_response: true,
                    seq: 5,
                    command: 0x0b,
                },
                payload: vec![0x02, 0x00],
            },
            nwk: 4660,
            cluster: 6,
            endpoint: 1,
            lqi: 120,
            group: 0,
        };
        assert_eq!(
            serde_json::to_string(&ZclPayload::from(&reply)).unwrap(),
            r#"{"clusterID":6,"header":{"frameControl":{"frameType":0,"manufacturerSpecific":false,"direction":1,"disableDefaultResponse":true,"reservedBits":0},"transactionSequenceNumber":5,"commandIdentifier":11},"address":4660,"data":{"type":"Buffer","data":[24,5,11,2,0]},"endpoint":1,"linkquality":120,"groupID":0,"wasBroadcast":false,"destinationEndpoint":1}"#
        );
    }
}
