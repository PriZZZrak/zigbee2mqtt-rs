//! Forming, resuming, opening, scanning and leaving a network.

use std::time::Duration;

use zigbee_ezsp::ids::{self, frame as fid};
use zigbee_ezsp::types::NetworkParameters;
use zigbee_ezsp::{Callback, Command, ProtocolVersion, Response, Status};

use super::EzspFront;
use crate::mesh::{HostEvent, Mesh, SimNetwork};

const STATUS_DELAY: Duration = Duration::from_millis(5);
const SCAN_TIME: Duration = Duration::from_millis(40);

/// How EmberZNet (7.4.5, EZSP 13) keeps the outgoing NWK frame counter across resets: a 4096
/// boundary in a token, the next one written as the counter crosses it, and `networkInit`
/// resuming one step above. A network formed on a counter given by `setValue` (a restore) stores
/// that counter rounded down and never moves it on until a `networkInit`, so a reset sends the
/// counter back below frames the devices have already heard (observed by zigbee-sim's authors).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Nonce {
    /// Written as the counter crosses each boundary.
    Tracks,
    /// Stuck at this boundary.
    Fixed(u32),
}

const NONCE_STEP: u32 = 0x1000;

fn boundary(counter: u32) -> u32 {
    counter & !(NONCE_STEP - 1)
}

fn stack_status(mesh: &mut Mesh, delay: Duration, status: Status) {
    mesh.tell(delay, HostEvent::Ezsp(Callback::StackStatus { status }));
}

impl EzspFront {
    pub(super) fn network_command(
        &mut self,
        mesh: &mut Mesh,
        v: ProtocolVersion,
        command: Command,
    ) -> Result<Response, Command> {
        let ok = Status::ok(v);
        let (frame_id, status) = match command {
            Command::NetworkInit { .. } => (fid::NETWORK_INIT, self.init(mesh, v)),
            Command::FormNetwork { parameters } => {
                (fid::FORM_NETWORK, self.form(mesh, v, parameters))
            }
            Command::LeaveNetwork { .. } => {
                let status = if mesh.leave() {
                    stack_status(mesh, STATUS_DELAY, Status::network_down(v));
                    ok
                } else {
                    Status::invalid_call(v)
                };
                (fid::LEAVE_NETWORK, status)
            }
            Command::PermitJoining { duration } => {
                let status = if mesh.up {
                    mesh.permit(duration);
                    let changed = match duration {
                        0 => Status::network_closed(v),
                        _ => Status::network_opened(v),
                    };
                    stack_status(mesh, Duration::ZERO, changed);
                    ok
                } else {
                    Status::network_down(v)
                };
                (fid::PERMIT_JOINING, status)
            }
            Command::StartScan {
                scan_type,
                channel_mask,
                ..
            } => {
                scan(mesh, v, scan_type, channel_mask);
                let status = if v.sec_man() { Status::SL_OK } else { ok };
                (fid::START_SCAN, status)
            }
            Command::NetworkState => {
                return Ok(Response::NetworkState {
                    state: if mesh.up {
                        ids::network_status::JOINED_NETWORK
                    } else {
                        ids::network_status::NO_NETWORK
                    },
                });
            }
            Command::GetNetworkParameters => return Ok(parameters(mesh, v)),
            Command::GetEui64 => return Ok(Response::GetEui64 { ieee: mesh.ieee() }),
            Command::GetNodeId => {
                let node_id = if mesh.up { 0x0000 } else { 0xFFFE };
                return Ok(Response::GetNodeId { node_id });
            }
            other => return Err(other),
        };
        Ok(Response::Status { frame_id, status })
    }

    /// Resume the stored network.
    fn init(&mut self, mesh: &mut Mesh, v: ProtocolVersion) -> Status {
        if mesh.up {
            return Status::invalid_call(v);
        }
        let Some(n) = mesh.network.as_mut() else {
            return Status::not_joined(v);
        };
        let stored = match self.nonce {
            Nonce::Tracks => boundary(n.frame_counter),
            Nonce::Fixed(at) => at,
        };
        n.frame_counter = stored.saturating_add(NONCE_STEP);
        self.nonce = Nonce::Tracks;
        mesh.up = true;
        stack_status(mesh, STATUS_DELAY, Status::network_up(v));
        Status::ok(v)
    }

    fn form(
        &mut self,
        mesh: &mut Mesh,
        v: ProtocolVersion,
        parameters: NetworkParameters,
    ) -> Status {
        let Some(security) = self.security.filter(|_| mesh.network.is_none()) else {
            return Status::invalid_call(v);
        };
        let given = self.pending_frame_counter.take();
        mesh.form(SimNetwork {
            channel: parameters.radio_channel,
            pan_id: parameters.pan_id,
            extended_pan_id: parameters.extended_pan_id,
            nwk_update_id: parameters.nwk_update_id,
            channel_mask: parameters.channels,
            network_key: security.network_key,
            key_sequence: security.network_key_sequence,
            tc_root: security.preconfigured_key,
            frame_counter: given.unwrap_or(0),
        });
        self.nonce = given.map_or(Nonce::Tracks, |at| Nonce::Fixed(boundary(at)));
        stack_status(mesh, STATUS_DELAY, Status::network_up(v));
        Status::ok(v)
    }
}

fn parameters(mesh: &Mesh, v: ProtocolVersion) -> Response {
    match mesh.network.as_ref().filter(|_| mesh.up) {
        Some(n) => Response::GetNetworkParameters {
            status: Status::ok(v),
            node_type: ids::node_type::COORDINATOR,
            parameters: NetworkParameters {
                extended_pan_id: n.extended_pan_id,
                pan_id: n.pan_id,
                radio_tx_power: 5,
                radio_channel: n.channel,
                join_method: 0,
                nwk_manager_id: 0,
                nwk_update_id: n.nwk_update_id,
                channels: n.channel_mask,
            },
        },
        None => Response::GetNetworkParameters {
            status: Status::not_joined(v),
            node_type: 0,
            parameters: NetworkParameters::default(),
        },
    }
}

/// An active scan finds the neighboring networks, an energy scan the noise on each channel.
fn scan(mesh: &mut Mesh, v: ProtocolVersion, scan_type: u8, channel_mask: u32) {
    let mut found: Vec<(u8, Callback)> = Vec::new();
    if scan_type == ids::scan_type::ACTIVE {
        let heard = mesh.neighbors.iter();
        let heard = heard.filter(|n| channel_mask & (1 << n.channel) != 0);
        found.extend(heard.map(|n| {
            let network = Callback::NetworkFound {
                channel: n.channel,
                pan_id: n.pan_id,
                extended_pan_id: n.extended_pan_id,
                allowing_join: n.permit_joining,
                stack_profile: 2,
                nwk_update_id: 0,
                lqi: 150,
                rssi: -70,
            };
            (n.channel, network)
        }));
    } else if scan_type == ids::scan_type::ENERGY {
        let levels = Mesh::energy(channel_mask).into_iter();
        found.extend(levels.map(|(channel, max_rssi)| {
            (channel, Callback::EnergyScanResult { channel, max_rssi })
        }));
    } else {
        return;
    }
    let last = found.last().map_or(26, |(channel, _)| *channel);
    for (channel, callback) in found {
        // channel after channel
        let delay = Duration::from_millis(u64::from(channel));
        mesh.tell(delay, HostEvent::Ezsp(callback));
    }
    let complete = Callback::ScanComplete {
        channel: last,
        status: Status::ok(v),
    };
    mesh.tell(SCAN_TIME, HostEvent::Ezsp(complete));
}
