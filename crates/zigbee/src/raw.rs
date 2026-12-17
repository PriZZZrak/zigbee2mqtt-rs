//! zigbee-herdsman `controller.sendRaw` for ZCL frames: a frame built from cluster and command
//! names (herdsman's tables), sent to an endpoint, a group or as an inter-PAN frame, answered
//! with the response as it came (no status check).

use std::time::Duration;

use adapter::Destination;
use anyhow::{Result, anyhow, bail};
use serde_json::Value as Json;

use super::request::{InterPanReply, ZclReply, ZclRequest};
use super::{CoreResult, Zigbee};
use protocol::types::Ieee;
use protocol::zcl::{self, Frame};

/// Where a raw frame goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RawDestination {
    Endpoint {
        nwk: u16,
        endpoint: u8,
    },
    Group(u16),
    /// herdsman `interPan`: to one device, or broadcast and (unless `disable_response`) the
    /// command's response waited for `timeout`. Sent on the channel the radio is on.
    InterPan {
        to: Option<Ieee>,
        timeout: Duration,
    },
}

/// The response to a raw frame.
#[derive(Debug, Clone)]
pub enum RawReply {
    Zcl(ZclReply),
    InterPan(InterPanReply),
}

/// A raw ZCL frame (herdsman `RawPayload`).
#[derive(Debug, Clone)]
pub struct RawZcl {
    pub destination: RawDestination,
    pub src_endpoint: u8,
    pub profile: u16,
    /// A cluster name or ID
    pub cluster: Json,
    /// A cluster specific command (else a global one)
    pub cluster_specific: bool,
    pub server_to_client: bool,
    pub disable_default_response: bool,
    pub manufacturer_code: Option<u16>,
    pub tsn: Option<u8>,
    /// A command name or ID
    pub command: Json,
    /// The command's parameters (an object), or the records of a global command (an array)
    pub payload: Json,
    /// Don't wait for the command's response (a default response is still awaited unless
    /// `disable_default_response`).
    pub disable_response: bool,
}

impl RawZcl {
    /// herdsman `sendRaw` with `interPan`: a cluster specific command, client to server,
    /// sequence number 0, no default response; the frame and the `(cluster, command)` of its
    /// response.
    fn inter_pan_frame(&self) -> Result<(Vec<u8>, u16, &'static zcl::Command)> {
        let cluster_name = cluster_name(&self.cluster)?;
        let (cluster, command) = zcl::lookup_command(&cluster_name, self.command.clone())?;
        let payload = command.encode_payload(&self.payload)?;
        let frame = Frame::request(true, command.id, 0, self.manufacturer_code, payload);
        Ok((frame.encode(), cluster, command))
    }

    /// The request: cluster, command and payload resolved and encoded; it waits for the
    /// command's response, else for a default response unless that is disabled (herdsman's
    /// adapters `sendZclFrameToEndpoint`).
    fn request(&self, nwk: u16, endpoint: u8) -> Result<ZclRequest> {
        let cluster_name = cluster_name(&self.cluster)?;
        let (cluster, command, response, payload) = if self.cluster_specific {
            if self.server_to_client {
                bail!("Server to client commands can't be sent raw");
            }
            let (cluster, command) = zcl::lookup_command(&cluster_name, self.command.clone())?;
            let payload = command.encode_payload(&self.payload)?;
            (cluster, command.id, command.response, payload)
        } else {
            let cluster = zcl::resolve_cluster(&cluster_name)
                .ok_or_else(|| anyhow!("Unknown cluster '{cluster_name}'"))?;
            let (command, payload) = zcl::encode_foundation(&self.command, &self.payload)?;
            (cluster, command.id, command.response, payload)
        };
        let response = response.filter(|_| !self.disable_response);
        let mut req = ZclRequest::global(nwk, endpoint, cluster, command, payload)
            .manufacturer(self.manufacturer_code)
            .profile(self.profile)
            .wait(response.is_some() || !self.disable_default_response)
            .reply(self.server_to_client, self.tsn);
        req.cluster_specific = self.cluster_specific;
        // only cluster specific responses are matched by command, global ones by kind
        req.response = response.filter(|_| self.cluster_specific);
        req.src_endpoint = self.src_endpoint;
        req.disable_default_response = Some(self.disable_default_response);
        Ok(req)
    }
}

fn cluster_name(cluster: &Json) -> Result<String> {
    match cluster {
        Json::String(s) => Ok(s.clone()),
        Json::Number(n) => Ok(n.to_string()),
        other => bail!("Invalid cluster '{other}'"),
    }
}

impl Zigbee {
    /// Sends a raw ZCL frame; a unicast (or an inter-PAN broadcast) returns the response it
    /// waited for.
    pub async fn send_raw_zcl(&self, raw: &RawZcl) -> CoreResult<Option<RawReply>> {
        match raw.destination {
            RawDestination::Endpoint { nwk, endpoint } => {
                let reply = self.zcl_exchange(raw.request(nwk, endpoint)?).await?;
                Ok(reply.map(RawReply::Zcl))
            }
            RawDestination::Group(group) => {
                let req = raw.request(0, 0xff)?.wait(false);
                self.zcl_multicast(Destination::Group(group), &req).await?;
                Ok(None)
            }
            RawDestination::InterPan { to, timeout } => {
                let reply = self.send_raw_inter_pan(raw, to, timeout).await?;
                Ok(reply.map(RawReply::InterPan))
            }
        }
    }

    async fn send_raw_inter_pan(
        &self,
        raw: &RawZcl,
        to: Option<Ieee>,
        timeout: Duration,
    ) -> Result<Option<InterPanReply>> {
        let (zcl, cluster, command) = raw.inter_pan_frame()?;
        let link = self.link()?;
        if let Some(to) = to {
            link.inter_pan_unicast(to, cluster, &zcl).await?;
            return Ok(None);
        }
        if raw.disable_response {
            link.inter_pan_broadcast(cluster, &zcl).await?;
            return Ok(None);
        }
        // herdsman's ember adapter words it so
        let Some(response) = command.response else {
            let name = &command.name;
            bail!("Command '{name}' has no response, cannot wait for response.");
        };
        let what = format!("Inter-PAN {name} response", name = command.name);
        let reply = self.inter_pan_exchange(&zcl, (cluster, response), &what, timeout);
        Ok(Some(reply.await?))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn raw(cluster_specific: bool, command: Json, payload: Json) -> RawZcl {
        RawZcl {
            destination: RawDestination::Endpoint {
                nwk: 0x1234,
                endpoint: 1,
            },
            src_endpoint: 1,
            profile: 0x0104,
            cluster: json!("genOnOff"),
            cluster_specific,
            server_to_client: false,
            disable_default_response: false,
            manufacturer_code: None,
            tsn: None,
            command,
            payload,
            disable_response: false,
        }
    }

    #[test]
    fn requests_wait_like_herdsman_adapters() {
        // a command without a response: the default response
        let req = raw(true, json!("toggle"), json!({}))
            .request(0x1234, 1)
            .unwrap();
        assert_eq!((req.cluster, req.command, req.wait), (6, 2, true));
        assert_eq!(req.disable_default_response, Some(false));
        // genGroups add -> addRsp
        let mut add = raw(true, json!("add"), json!({"groupid": 3, "groupname": ""}));
        add.cluster = json!("genGroups");
        let req = add.request(0x1234, 1).unwrap();
        assert_eq!((req.response, req.wait), (Some(0), true));
        // read -> readRsp, matched as a global response
        let req = raw(false, json!("read"), json!([{"attrId": 0}]))
            .request(0x1234, 1)
            .unwrap();
        assert_eq!(
            (req.cluster_specific, req.response, req.wait),
            (false, None, true)
        );
        // nothing to wait for
        let mut quiet = raw(true, json!("off"), json!({}));
        quiet.disable_default_response = true;
        assert!(!quiet.request(0x1234, 1).unwrap().wait);
    }
}
