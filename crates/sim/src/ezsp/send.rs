//! Sending frames: to a node, to a group and to everybody.

use zigbee_ezsp::ids::{self, frame as fid};
use zigbee_ezsp::{ApsFrame, ProtocolVersion, Response, Status};
use zigbee_primitives::NodeId;
use zigbee_primitives::wire::{Reader, Truncated};

use super::EzspFront;
use crate::device::Outgoing;
use crate::mesh::{Confirm, Mesh};

/// Commands the codec crate doesn't know.
const SEND_MULTICAST: u16 = 0x0038;
const SET_MULTICAST_TABLE_ENTRY: u16 = 0x0064;

/// EMBER_MAX_MESSAGE_LIMIT_REACHED, SL_STATUS_ZIGBEE_MAX_MESSAGE_LIMIT_REACHED.
fn message_limit(v: ProtocolVersion) -> Status {
    let legacy = !v.sl_status();
    Status {
        raw: if legacy { 0x72 } else { 0x0C03 },
        legacy,
    }
}

/// `sendMulticast`'s parameters.
struct Multicast {
    aps: ApsFrame,
    tag: u16,
    payload: Vec<u8>,
}

impl Multicast {
    fn read(r: &mut Reader<'_>, v: ProtocolVersion) -> Result<Self, Truncated> {
        let aps = ApsFrame::read(r)?;
        let _hops_and_nonmember_radius = r.u16()?;
        let tag = if v.sl_status() {
            // broadcast address, alias, NWK sequence number
            r.bytes(5)?;
            r.u16()?
        } else {
            u16::from(r.u8()?)
        };
        let payload = r.u8_prefixed()?.to_vec();
        Ok(Multicast { aps, tag, payload })
    }
}

fn outgoing(aps: &ApsFrame, payload: Vec<u8>) -> Outgoing {
    Outgoing {
        profile: aps.profile_id,
        cluster: aps.cluster_id,
        source_endpoint: aps.source_endpoint,
        destination_endpoint: aps.destination_endpoint,
        payload,
    }
}

/// The frame with the APS sequence number the stack gave it, as `messageSentHandler` has it.
fn numbered(aps: ApsFrame, sequence: u8) -> ApsFrame {
    ApsFrame { sequence, ..aps }
}

impl EzspFront {
    pub(super) fn send_unicast(
        &mut self,
        mesh: &mut Mesh,
        v: ProtocolVersion,
        destination: NodeId,
        (aps, tag, payload): (ApsFrame, u16, Vec<u8>),
    ) -> Response {
        let out = outgoing(&aps, payload);
        let response = |status, aps_sequence| Response::Sent {
            frame_id: fid::SEND_UNICAST,
            status,
            aps_sequence,
        };
        if !mesh.up {
            return response(Status::network_down(v), 0);
        }
        if mesh.is_busy(destination, &out) {
            return response(message_limit(v), 0);
        }
        let aps_sequence = mesh.next_aps_seq();
        let confirm = Confirm::Ezsp {
            kind: ids::outgoing::DIRECT,
            destination,
            aps: numbered(aps, aps_sequence),
            tag,
        };
        mesh.send(destination, out, confirm);
        response(Status::ok(v), aps_sequence)
    }

    pub(super) fn send_broadcast(
        &mut self,
        mesh: &mut Mesh,
        v: ProtocolVersion,
        destination: NodeId,
        (aps, tag, payload): (ApsFrame, u16, Vec<u8>),
    ) -> Response {
        let aps_sequence = mesh.next_aps_seq();
        let status = if mesh.up {
            let out = outgoing(&aps, payload);
            let confirm = Confirm::Ezsp {
                kind: ids::outgoing::BROADCAST,
                destination,
                aps: numbered(aps, aps_sequence),
                tag,
            };
            mesh.send(destination, out, confirm);
            Status::ok(v)
        } else {
            Status::network_down(v)
        };
        Response::Sent {
            frame_id: fid::SEND_BROADCAST,
            status,
            aps_sequence,
        }
    }

    /// The two commands for groups; `None`: another command.
    pub(super) fn group_command(
        &mut self,
        mesh: &mut Mesh,
        v: ProtocolVersion,
        frame_id: u16,
        params: &[u8],
    ) -> Option<Response> {
        let r = &mut Reader::new(params);
        match frame_id {
            SEND_MULTICAST => {
                let m = Multicast::read(r, v).ok()?;
                let aps_sequence = mesh.next_aps_seq();
                let status = if mesh.up {
                    let group = m.aps.group_id;
                    let out = outgoing(&m.aps, m.payload);
                    let confirm = Confirm::Ezsp {
                        kind: ids::outgoing::MULTICAST,
                        destination: group,
                        aps: numbered(m.aps, aps_sequence),
                        tag: m.tag,
                    };
                    mesh.groupcast(group, out, confirm);
                    Status::ok(v)
                } else {
                    Status::network_down(v)
                };
                Some(Response::Sent {
                    frame_id,
                    status,
                    aps_sequence,
                })
            }
            SET_MULTICAST_TABLE_ENTRY => {
                let (index, group, endpoint) = (r.u8().ok()?, r.u16().ok()?, r.u8().ok()?);
                // endpoint 0: the entry isn't used
                if endpoint == 0 {
                    self.multicast_table.remove(&index);
                } else {
                    self.multicast_table.insert(index, (group, endpoint));
                }
                mesh.groups = self.multicast_table.values().copied().collect();
                Some(Response::Status {
                    frame_id,
                    status: Status::ok(v),
                })
            }
            _ => None,
        }
    }
}
