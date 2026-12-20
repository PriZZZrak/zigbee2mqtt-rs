//! Forming, resuming, opening and scanning.

use std::time::Duration;

use zigbee_primitives::wire::Writer;
use zigbee_primitives::{ExtPanId, Key, NodeId};
use zigbee_znp::ids::{self, nv, state, status};
use zigbee_znp::{Beacon, Indication};

use super::ZnpFront;
use super::nv::array;
use crate::mesh::{HostEvent, Mesh, SimNetwork};

fn tell(mesh: &mut Mesh, milliseconds: u64, indication: Indication) {
    let delay = Duration::from_millis(milliseconds);
    mesh.tell(delay, HostEvent::Znp(indication));
}

impl ZnpFront {
    /// Form a network from the configuration items.
    pub(super) fn form(&mut self, mesh: &mut Mesh) -> u8 {
        let item = |id| self.nv.get(&id).map(Vec::as_slice);
        let coordinator = item(nv::LOGICAL_TYPE).and_then(<[u8]>::first) == Some(&0);
        if !coordinator || mesh.network.is_some() {
            return status::FAILURE;
        }
        let key = |id| item(id).and_then(|v| array(v, 0)).map(Key);
        let channels = item(nv::CHANLIST).and_then(|v| array(v, 0));
        let mask = match self.primary_mask {
            0 => channels.map_or(1 << 11, u32::from_le_bytes),
            mask => mask,
        };
        let extended = item(nv::EXTENDED_PAN_ID).and_then(|v| array(v, 0));
        let pan_id = item(nv::PANID).and_then(|v| array(v, 0));
        mesh.form(SimNetwork {
            channel: (11..=26u8).find(|c| mask & (1 << c) != 0).unwrap_or(11),
            pan_id: pan_id.map_or(0x1A62, u16::from_le_bytes),
            extended_pan_id: extended
                .map_or_else(|| ExtPanId(mesh.ieee().0), ExtPanId::from_le_bytes),
            nwk_update_id: 0,
            channel_mask: mask,
            network_key: key(nv::PRECFGKEY).unwrap_or(Key([0x01; 16])),
            key_sequence: 0,
            tc_root: key(nv::TCLK_SEED).unwrap_or(Key([0x5A; 16])),
            frame_counter: 0,
        });
        self.state = state::ZB_COORD;
        let states = [(5, state::COORD_STARTING), (10, state::ZB_COORD)];
        for (delay, state) in states {
            tell(mesh, delay, Indication::StateChange { state });
        }
        let done = Indication::Commissioning {
            status: 0,
            mode: ids::commissioning::FORMATION,
            remaining: 0,
        };
        tell(mesh, 15, done);
        status::SUCCESS
    }

    /// `ZDO_STARTUP_FROM_APP`: 0 resumed the stored network, 2 there is none.
    pub(super) fn start(&mut self, mesh: &mut Mesh) -> u8 {
        if mesh.network.is_none() {
            return 2;
        }
        mesh.up = true;
        self.state = state::ZB_COORD;
        let state = state::ZB_COORD;
        tell(mesh, 5, Indication::StateChange { state });
        0
    }

    /// `ZDO_MGMT_PERMIT_JOIN_REQ`: to the coordinator, to one router, or to all of them.
    pub(super) fn permit_join(&mut self, mesh: &mut Mesh, to: NodeId, duration: u8) -> u8 {
        if !mesh.up {
            return status::FAILURE;
        }
        let everybody = to >= 0xFFF8;
        mesh.allow_joins = true;
        mesh.well_known_ok = !mesh.install_code_only;
        if everybody {
            for router in mesh.routers() {
                mesh.permit_router(router, duration);
            }
        } else if let Some(router) = mesh.ieee_of(to) {
            mesh.permit_router(router, duration);
        }
        if everybody || to == 0x0000 {
            mesh.permit(duration);
            tell(mesh, 0, Indication::PermitJoin { duration });
        }
        status::SUCCESS
    }

    pub(super) fn network_info(&self, mesh: &Mesh) -> Vec<u8> {
        let n = mesh.network.as_ref().filter(|_| mesh.up);
        let mut v = Vec::new();
        v.put_u16(if mesh.up { 0x0000 } else { 0xFFFE });
        v.put_u8(self.state);
        v.put_u16(n.map_or(0xFFFF, |n| n.pan_id));
        v.put_u16(0xFFFE);
        v.put_ext_pan_id(n.map_or(ExtPanId(0), |n| n.extended_pan_id));
        v.put_u64(0);
        v.put_u8(n.map_or(0, |n| n.channel));
        v
    }
}

/// `ZDO_NWK_DISCOVERY_REQ`: the networks in range.
pub(super) fn discover(mesh: &mut Mesh, channel_mask: u32) {
    let heard = mesh.neighbors.iter();
    let heard = heard.filter(|n| channel_mask & (1 << n.channel) != 0);
    let beacons = heard.map(|n| Beacon {
        source: 0x0000,
        pan_id: n.pan_id,
        channel: n.channel,
        permit_joining: n.permit_joining,
        router_capacity: true,
        device_capacity: true,
        protocol_version: 2,
        stack_profile: 2,
        lqi: 150,
        depth: 0,
        update_id: 0,
        extended_pan_id: n.extended_pan_id,
    });
    let beacons: Vec<Beacon> = beacons.collect();
    if !beacons.is_empty() {
        tell(mesh, 20, Indication::Beacons(beacons));
    }
    tell(mesh, 40, Indication::DiscoveryDone { status: 0 });
}
