//! The coordinator as a node of its own network: the ZDO requests the host sends to itself, and
//! moving the network to another channel.

use std::time::Duration;

use zigbee_zdo::{Body, Message, NodeDescriptor, SimpleDescriptor, status};

use super::{Addressing, HostEvent, Mesh, MeshEvent};
use crate::device::{Outgoing, zdo_reply};

/// An energy scan takes longer than any other answer of the coordinator.
const SCAN_DELAY: Duration = Duration::from_millis(30);
const ANSWER_DELAY: Duration = Duration::from_millis(5);
/// ScanDuration of a Mgmt_NWK_Update_req that changes the channel.
const CHANGE_CHANNEL: u8 = 0xFE;

/// An application endpoint the host registered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CoordinatorEndpoint {
    pub endpoint: u8,
    pub profile_id: u16,
    pub device_id: u16,
    pub input_clusters: Vec<u16>,
    pub output_clusters: Vec<u16>,
}

impl Mesh {
    /// Register an endpoint; `false` when it is registered already.
    pub fn register(&mut self, endpoint: CoordinatorEndpoint) -> bool {
        if (self.endpoints.iter()).any(|e| e.endpoint == endpoint.endpoint) {
            return false;
        }
        self.endpoints.push(endpoint);
        true
    }

    /// A frame the host sends to the coordinator itself: its stack answers the ZDO requests.
    pub(super) fn answer_itself(&mut self, out: &Outgoing) {
        if out.profile != zigbee_zdo::PROFILE_ID {
            return;
        }
        let Ok(request) = Message::parse(out.cluster, &out.payload) else {
            return;
        };
        let scans = matches!(request.body, Body::MgmtNwkUpdateReq { .. });
        let Some(body) = self.coordinator_body(request.body) else {
            return;
        };
        let aps_seq = self.next_aps_seq();
        let event = MeshEvent::Incoming {
            nwk: 0x0000,
            ieee: self.ieee(),
            lqi: 255,
            rssi: 0,
            aps_seq,
            to: Addressing::Unicast,
            out: zdo_reply(request.tsn, body),
        };
        let delay = if scans { SCAN_DELAY } else { ANSWER_DELAY };
        self.tell(delay, HostEvent::Mesh(event));
    }

    fn coordinator_body(&mut self, request: Body) -> Option<Body> {
        Some(match request {
            Body::NodeDescReq { .. } => Body::NodeDescRsp {
                status: status::SUCCESS,
                nwk: 0x0000,
                descriptor: Some(NodeDescriptor {
                    byte0: 0,
                    byte1: 0x40,
                    mac_capabilities: 0x8F,
                    manufacturer_code: 0,
                    max_buffer_size: 82,
                    max_incoming_transfer: 82,
                    // revision 22, primary trust center
                    server_mask: 22 << 9 | 1,
                    max_outgoing_transfer: 82,
                    descriptor_capability: 0,
                }),
            },
            Body::ActiveEpReq { .. } => Body::ActiveEpRsp {
                status: status::SUCCESS,
                nwk: 0x0000,
                endpoints: self.endpoints.iter().map(|e| e.endpoint).collect(),
            },
            Body::SimpleDescReq { endpoint, .. } => {
                let found = self.endpoints.iter().find(|e| e.endpoint == endpoint);
                let descriptor = found.map(|e| SimpleDescriptor {
                    endpoint,
                    profile_id: e.profile_id,
                    device_id: e.device_id,
                    device_version: 0,
                    input_clusters: e.input_clusters.clone(),
                    output_clusters: e.output_clusters.clone(),
                });
                Body::SimpleDescRsp {
                    status: descriptor.as_ref().map_or(status::NOT_ACTIVE, |_| 0),
                    nwk: 0x0000,
                    descriptor,
                }
            }
            Body::IeeeAddrReq { .. } => Body::IeeeAddrRsp {
                status: status::SUCCESS,
                ieee: self.ieee(),
                nwk: 0x0000,
                associated: None,
            },
            Body::MgmtNwkUpdateReq {
                channel_mask,
                scan_duration,
                ..
            } => self.network_update(channel_mask, scan_duration)?,
            other => self.table_body(None, &other)?,
        })
    }

    /// Move the network to another channel; every device follows.
    pub fn change_channel(&mut self, channel: u8) {
        if let Some(n) = self.network.as_mut() {
            n.channel = channel;
            n.nwk_update_id = n.nwk_update_id.wrapping_add(1);
        }
    }

    /// A Mgmt_NWK_Update_req the coordinator handles itself: a channel change (duration 0xFE)
    /// moves the network; an energy scan (0 to 5) is answered with the energies in 802.15.4 ED
    /// units.
    pub fn network_update(&mut self, channel_mask: u32, scan_duration: u8) -> Option<Body> {
        if scan_duration == CHANGE_CHANNEL {
            if let Some(channel) = (11..=26u8).find(|c| channel_mask & (1 << c) != 0) {
                self.change_channel(channel);
            }
            return None;
        }
        if scan_duration > 5 {
            return None;
        }
        let units = |dbm: i8| (i32::from(dbm) + 100).clamp(0, 40) * 255 / 40;
        let energy = Mesh::energy(channel_mask).into_iter();
        Some(Body::MgmtNwkUpdateNotify {
            status: status::SUCCESS,
            scanned_channels: channel_mask,
            total_transmissions: 100,
            transmission_failures: 0,
            energy: (energy.map(|(_, dbm)| u8::try_from(units(dbm)).unwrap_or(u8::MAX))).collect(),
        })
    }

    /// A network update broadcast, which the coordinator hears too.
    pub fn network_update_broadcast(&mut self, out: &Outgoing) {
        if out.profile == zigbee_zdo::PROFILE_ID
            && let Ok(request) = Message::parse(out.cluster, &out.payload)
            && let Body::MgmtNwkUpdateReq {
                channel_mask,
                scan_duration: CHANGE_CHANNEL,
                ..
            } = request.body
        {
            self.network_update(channel_mask, CHANGE_CHANNEL);
        }
    }

    /// Energy per channel in the mask, dBm.
    pub fn energy(channel_mask: u32) -> Vec<(u8, i8)> {
        let level = |c: u8| -95 + i8::try_from((u16::from(c) * 7) % 30).unwrap_or(0);
        (11..=26u8)
            .filter(|c| channel_mask & (1 << c) != 0)
            .map(|c| (c, level(c)))
            .collect()
    }
}
