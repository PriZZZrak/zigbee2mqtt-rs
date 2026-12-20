//! The device as a node: its descriptors, bindings, addresses and leaving.

use zigbee_primitives::{Ieee, NodeId};
use zigbee_zcl::cluster_id;
use zigbee_zdo::{Body, Message, NodeDescriptor, SimpleDescriptor, status};

use super::{Context, DeviceState, Outgoing, Reaction, SimDevice, Task};
use crate::mesh::Addressing;
use crate::ncp::ReportTiming;

/// Bindings in one Mgmt_Bind_rsp: what fits an unfragmented frame.
const BINDINGS_PER_PAGE: usize = 3;
/// Bindings a device can store.
const BINDING_TABLE_SIZE: usize = 32;
/// Mgmt_Leave_req flags: join again.
const REJOIN: u8 = 0x80;
/// A response's cluster is its request's with this bit.
const RESPONSE: u16 = 0x8000;
/// Power descriptor: mains, or a disposable battery; full.
const MAINS_POWERED: u16 = 0xC110;
const BATTERY_POWERED: u16 = 0xC440;

/// The ZDO frame with `body`.
pub(crate) fn zdo_reply(tsn: u8, body: Body) -> Outgoing {
    let (cluster, payload) = Message { tsn, body }.encode();
    zdo_frame(cluster, payload)
}

fn zdo_frame(cluster: u16, payload: Vec<u8>) -> Outgoing {
    Outgoing {
        profile: zigbee_zdo::PROFILE_ID,
        cluster,
        source_endpoint: zigbee_zdo::ENDPOINT,
        destination_endpoint: zigbee_zdo::ENDPOINT,
        payload,
    }
}

/// The address a request is about, for those that name one.
fn about(body: &Body) -> Option<NodeId> {
    match body {
        Body::NodeDescReq { nwk }
        | Body::PowerDescReq { nwk }
        | Body::SimpleDescReq { nwk, .. }
        | Body::ActiveEpReq { nwk }
        | Body::IeeeAddrReq { nwk, .. } => Some(*nwk),
        _ => None,
    }
}

impl SimDevice {
    fn node_descriptor(&self) -> NodeDescriptor {
        let (logical, mac) = match (self.router, self.sleepy) {
            (true, _) => (1, 0x8E),
            (false, true) => (2, 0x80),
            (false, false) => (2, 0x88),
        };
        NodeDescriptor {
            byte0: logical,
            byte1: 0x40,
            mac_capabilities: mac,
            manufacturer_code: self.manufacturer_code,
            max_buffer_size: 82,
            max_incoming_transfer: 82,
            server_mask: 22 << 9,
            max_outgoing_transfer: 82,
            descriptor_capability: 0,
        }
    }

    fn simple_descriptor(&self, endpoint: u8) -> Option<SimpleDescriptor> {
        self.endpoint(endpoint).map(|e| SimpleDescriptor {
            endpoint: e.endpoint,
            profile_id: e.profile_id,
            device_id: e.device_id,
            device_version: 1,
            input_clusters: e.servers.keys().copied().collect(),
            output_clusters: e.clients.clone(),
        })
    }

    /// The announcement it broadcasts after joining or switching on.
    pub fn announce(&self, nwk: NodeId) -> Outgoing {
        let body = Body::DeviceAnnce {
            nwk,
            ieee: self.ieee,
            capability: self.node_descriptor().mac_capabilities,
        };
        zdo_reply(0x80, body)
    }

    pub(super) fn handle_zdo(
        &mut self,
        state: &mut DeviceState,
        cx: &Context,
        to: Addressing,
        out: &Outgoing,
        refuse: Option<u8>,
    ) -> Reaction {
        let mut reaction = Reaction::default();
        let Ok(request) = Message::parse(out.cluster, &out.payload) else {
            return reaction;
        };
        // a response, or an announce of another device
        if out.cluster & RESPONSE != 0 || matches!(request.body, Body::DeviceAnnce { .. }) {
            return reaction;
        }
        let unicast = to == Addressing::Unicast;
        let refuse = refuse.or_else(|| {
            let elsewhere = about(&request.body).is_some_and(|nwk| nwk != cx.nwk);
            elsewhere.then_some(status::DEVICE_NOT_FOUND)
        });
        if let Some(status) = refuse {
            if unicast {
                let payload = vec![request.tsn, status];
                let refusal = zdo_frame(out.cluster | RESPONSE, payload);
                reaction.replies.push(refusal);
            }
            return reaction;
        }
        let Some(body) = self.zdo_answer(state, cx, request.body, &mut reaction) else {
            return reaction;
        };
        let searched = match &body {
            Body::NwkAddrRsp { ieee, .. } => *ieee == self.ieee,
            Body::IeeeAddrRsp { .. } => true,
            Body::MatchDescRsp { endpoints, .. } => !endpoints.is_empty(),
            _ => false,
        };
        // to a broadcast answers only the device it looks for
        if unicast || searched {
            reaction.replies.push(zdo_reply(request.tsn, body));
        }
        reaction
    }

    fn zdo_answer(
        &self,
        state: &mut DeviceState,
        cx: &Context,
        request: Body,
        reaction: &mut Reaction,
    ) -> Option<Body> {
        let nwk = cx.nwk;
        Some(match request {
            Body::NodeDescReq { .. } => Body::NodeDescRsp {
                status: status::SUCCESS,
                nwk,
                descriptor: Some(self.node_descriptor()),
            },
            Body::PowerDescReq { .. } => Body::PowerDescRsp {
                status: status::SUCCESS,
                nwk,
                descriptor: Some(if self.router || !self.sleepy {
                    MAINS_POWERED
                } else {
                    BATTERY_POWERED
                }),
            },
            Body::ActiveEpReq { .. } => Body::ActiveEpRsp {
                status: status::SUCCESS,
                nwk,
                endpoints: self.endpoints.iter().map(|e| e.endpoint).collect(),
            },
            Body::SimpleDescReq { endpoint, .. } => {
                let descriptor = self.simple_descriptor(endpoint);
                Body::SimpleDescRsp {
                    status: match descriptor {
                        Some(_) => status::SUCCESS,
                        None => status::NOT_ACTIVE,
                    },
                    nwk,
                    descriptor,
                }
            }
            Body::MatchDescReq {
                profile_id,
                input_clusters,
                output_clusters,
                ..
            } => Body::MatchDescRsp {
                status: status::SUCCESS,
                nwk,
                endpoints: self.matching(profile_id, &input_clusters, &output_clusters),
            },
            Body::IeeeAddrReq { .. } => Body::IeeeAddrRsp {
                status: status::SUCCESS,
                ieee: self.ieee,
                nwk,
                associated: None,
            },
            Body::NwkAddrReq { ieee, .. } => Body::NwkAddrRsp {
                status: if ieee == self.ieee {
                    status::SUCCESS
                } else {
                    status::DEVICE_NOT_FOUND
                },
                ieee,
                nwk,
                associated: None,
            },
            Body::MgmtLeaveReq { ieee, flags } if ieee == self.ieee || ieee == Ieee::ZERO => {
                reaction.leave = Some(flags & REJOIN != 0);
                Body::MgmtLeaveRsp {
                    status: status::SUCCESS,
                }
            }
            // an end device has no tables, and lets nobody join
            Body::MgmtLqiReq { start_index } => Body::MgmtLqiRsp {
                status: status::NOT_SUPPORTED,
                total: 0,
                start_index,
                neighbors: Vec::new(),
            },
            Body::MgmtRtgReq { start_index } => Body::MgmtRtgRsp {
                status: status::NOT_SUPPORTED,
                total: 0,
                start_index,
                routes: Vec::new(),
            },
            Body::MgmtPermitJoiningReq { .. } => Body::MgmtPermitJoiningRsp {
                status: status::INV_REQUESTTYPE,
            },
            other => return self.binding_answer(state, cx, other, reaction),
        })
    }

    fn matching(&self, profile: u16, inputs: &[u16], outputs: &[u16]) -> Vec<u8> {
        let matches = self.endpoints.iter().filter(|e| {
            e.profile_id == profile
                && (inputs.iter().any(|c| e.servers.contains_key(c))
                    || outputs.iter().any(|c| e.clients.contains(c)))
        });
        matches.map(|e| e.endpoint).collect()
    }

    fn binding_answer(
        &self,
        state: &mut DeviceState,
        cx: &Context,
        request: Body,
        reaction: &mut Reaction,
    ) -> Option<Body> {
        Some(match request {
            Body::BindReq(binding) => {
                let known = state.bindings.contains(&binding);
                let status = if binding.source != self.ieee
                    || self.endpoint(binding.source_endpoint).is_none()
                {
                    status::INVALID_EP
                } else if !known && state.bindings.len() >= BINDING_TABLE_SIZE {
                    status::TABLE_FULL
                } else {
                    status::SUCCESS
                };
                if status == status::SUCCESS && !known {
                    state.bindings.push(binding);
                    if binding.cluster == cluster_id::POLL_CONTROL
                        && cx.timing == ReportTiming::AsConfigured
                    {
                        let endpoint = binding.source_endpoint;
                        let interval = self.check_in_interval(endpoint);
                        let task = interval.map(|every| (every, Task::CheckIn(endpoint)));
                        reaction.tasks.extend(task);
                    }
                }
                Body::BindRsp { status }
            }
            Body::UnbindReq(binding) => {
                let before = state.bindings.len();
                state.bindings.retain(|b| *b != binding);
                Body::UnbindRsp {
                    status: if state.bindings.len() < before {
                        status::SUCCESS
                    } else {
                        status::NO_ENTRY
                    },
                }
            }
            Body::MgmtBindReq { start_index } => {
                let from = state.bindings.iter().skip(usize::from(start_index));
                Body::MgmtBindRsp {
                    status: status::SUCCESS,
                    total: u8::try_from(state.bindings.len()).unwrap_or(u8::MAX),
                    start_index,
                    bindings: from.take(BINDINGS_PER_PAGE).copied().collect(),
                }
            }
            _ => return None,
        })
    }
}
