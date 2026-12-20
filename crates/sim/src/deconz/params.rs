//! The parameters. Those of the network are inputs to formation while offline, and read back the
//! running network while connected.

use zigbee_deconz::ids::{param, status};
use zigbee_primitives::{ExtPanId, Ieee, Key};

use super::DeconzFront;
use crate::mesh::{Mesh, SimNetwork};

fn array<const N: usize>(value: &[u8], at: usize) -> Option<[u8; N]> {
    value.get(at..at + N)?.try_into().ok()
}

/// What a parameter reads as before it was ever written.
fn unset(p: u8) -> Option<Vec<u8>> {
    Some(match p {
        param::NWK_PANID => vec![0xFF, 0xFF],
        // a stick ships as a coordinator
        param::APS_DESIGNED_COORDINATOR => vec![1],
        param::SECURITY_MODE | param::USE_PREDEFINED_NWK_PANID | param::NWK_UPDATE_ID => vec![0],
        param::CHANNEL_MASK | param::WATCHDOG_TTL | param::NWK_FRAME_COUNTER => vec![0; 4],
        param::APS_EXTENDED_PANID | param::TRUST_CENTER_ADDRESS => vec![0; 8],
        param::APP_ZDP_RESPONSE_HANDLING => vec![0; 2],
        _ => return None,
    })
}

impl DeconzFront {
    fn param<const N: usize>(&self, p: u8, at: usize) -> Option<[u8; N]> {
        array(self.params.get(&p)?, at)
    }

    /// A parameter of the running network.
    fn of_network(n: &SimNetwork, p: u8) -> Option<Vec<u8>> {
        Some(match p {
            param::NWK_PANID => n.pan_id.to_le_bytes().to_vec(),
            param::NWK_UPDATE_ID => vec![n.nwk_update_id],
            param::NWK_FRAME_COUNTER => n.frame_counter.to_le_bytes().to_vec(),
            _ => return None,
        })
    }

    pub(super) fn read(&self, mesh: &Mesh, p: u8, extra: &[u8]) -> Option<Vec<u8>> {
        let net = mesh.network.as_ref().filter(|_| mesh.up);
        Some(match p {
            param::MAC_ADDRESS => mesh.ieee().to_le_bytes().to_vec(),
            param::NWK_ADDRESS => {
                let nwk: u16 = if mesh.up { 0x0000 } else { 0xFFFE };
                nwk.to_le_bytes().to_vec()
            }
            param::NWK_EXTENDED_PANID => {
                let id = net.map_or(ExtPanId(0), |n| n.extended_pan_id);
                id.to_le_bytes().to_vec()
            }
            param::CURRENT_CHANNEL => vec![net.map_or(0, |n| n.channel)],
            param::NETWORK_KEY => {
                // the key number comes first
                let key = match net {
                    Some(n) => n.network_key.0,
                    None => self.param(p, 1).unwrap_or_default(),
                };
                let mut v = vec![extra.first().copied().unwrap_or(0)];
                v.extend_from_slice(&key);
                v
            }
            param::LINK_KEY => {
                let ieee = Ieee::from_le_bytes(array(extra, 0)?);
                let key = self.link_keys.get(&ieee)?;
                let mut v = ieee.to_le_bytes().to_vec();
                v.extend_from_slice(&key.0);
                v
            }
            param::PROTOCOL_VERSION => 0x0108u16.to_le_bytes().to_vec(),
            param::PERMIT_JOIN => vec![u8::from(mesh.permit_open())],
            _ => {
                let running = net.and_then(|n| Self::of_network(n, p));
                let written = || self.params.get(&p).cloned();
                return running.or_else(written).or_else(|| unset(p));
            }
        })
    }

    pub(super) fn write(&mut self, mesh: &mut Mesh, p: u8, value: &[u8]) -> u8 {
        match p {
            param::MAC_ADDRESS => {
                let Some(bytes) = array(value, 0) else {
                    return status::INVALID_VALUE;
                };
                let ieee = Ieee::from_le_bytes(bytes);
                mesh.ieee_override = (ieee != mesh.factory_ieee).then_some(ieee);
                return status::SUCCESS;
            }
            param::PERMIT_JOIN => {
                if !mesh.up {
                    return status::NO_NETWORK;
                }
                mesh.allow_joins = true;
                mesh.well_known_ok = true;
                mesh.permit(value.first().copied().unwrap_or(0));
                return status::SUCCESS;
            }
            param::LINK_KEY => {
                let (Some(ieee), Some(key)) = (array(value, 0), array(value, 8)) else {
                    return status::INVALID_VALUE;
                };
                let (ieee, key) = (Ieee::from_le_bytes(ieee), Key(key));
                self.link_keys.insert(ieee, key);
                if ieee != mesh.ieee() {
                    mesh.join_keys.insert(ieee, key);
                    mesh.schedule_joins();
                }
                return status::SUCCESS;
            }
            param::NWK_FRAME_COUNTER => {
                let Some(bytes) = array(value, 0) else {
                    return status::INVALID_VALUE;
                };
                if let Some(n) = mesh.network.as_mut() {
                    n.frame_counter = u32::from_le_bytes(bytes);
                }
            }
            // no longer a coordinator, while offline: the network is gone
            param::APS_DESIGNED_COORDINATOR if value.first() == Some(&0) && !mesh.up => {
                mesh.leave();
            }
            param::NWK_UPDATE_ID => {
                let up = mesh.up;
                let n = mesh.network.as_mut().filter(|_| up);
                if let (Some(n), Some(id)) = (n, value.first()) {
                    n.nwk_update_id = *id;
                }
            }
            _ => {}
        }
        self.params.insert(p, value.to_vec());
        status::SUCCESS
    }

    /// The network the parameters describe.
    fn configured(&self, mesh: &Mesh) -> Option<SimNetwork> {
        let designed = self.params.get(&param::APS_DESIGNED_COORDINATOR);
        if designed.is_some_and(|d| d.first() != Some(&1)) {
            return None;
        }
        let mask = self.param(param::CHANNEL_MASK, 0);
        let mask = mask.map_or(1 << 11, u32::from_le_bytes);
        let pan_id = self.param(param::NWK_PANID, 0);
        let extended = self.param(param::APS_EXTENDED_PANID, 0);
        let counter = self.param(param::NWK_FRAME_COUNTER, 0);
        let [nwk_update_id] = self.param(param::NWK_UPDATE_ID, 0).unwrap_or_default();
        Some(SimNetwork {
            channel: (11..=26u8).find(|c| mask & (1 << c) != 0).unwrap_or(11),
            pan_id: pan_id.map_or(0x1A62, u16::from_le_bytes),
            extended_pan_id: extended
                .map_or_else(|| ExtPanId(mesh.ieee().0), ExtPanId::from_le_bytes),
            nwk_update_id,
            channel_mask: mask,
            network_key: Key(self.param(param::NETWORK_KEY, 1)?),
            key_sequence: 0,
            tc_root: Key([0; 16]),
            frame_counter: counter.map_or(0, u32::from_le_bytes),
        })
    }

    /// Parameters written since going offline form a new network; unchanged ones resume the
    /// stored one.
    pub(super) fn connect(&mut self, mesh: &mut Mesh) -> bool {
        let wanted = self.configured(mesh);
        let same = match (&mesh.network, &wanted) {
            (Some(n), Some(w)) => {
                (n.pan_id, n.extended_pan_id, n.network_key)
                    == (w.pan_id, w.extended_pan_id, w.network_key)
            }
            (Some(_), None) => true,
            _ => false,
        };
        if same {
            mesh.up = true;
        } else if let Some(w) = wanted {
            mesh.leave();
            mesh.form(w);
        } else {
            return false;
        }
        // written before formation, it now belongs to the network
        self.params.remove(&param::NWK_FRAME_COUNTER);
        true
    }
}
