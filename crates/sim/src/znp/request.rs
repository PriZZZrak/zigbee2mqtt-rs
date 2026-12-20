//! The synchronous requests of the host.

use zigbee_primitives::wire::Writer;
use zigbee_primitives::{Ieee, Key};
use zigbee_znp::Request;
use zigbee_znp::ids::{self, addr_mode, status};

use super::ZnpFront;
use super::data::AfData;
use super::network::discover;
use crate::install_code;
use crate::mesh::{CoordinatorEndpoint, Mesh};

/// ZDO cluster of a network update request.
const MGMT_NWK_UPDATE_REQ: u16 = 0x0038;
/// `afStatus_DUPLICATE`
const DUPLICATE_ENDPOINT: u8 = 0xB8;
/// What fits one `SYS_OSAL_NV_READ` response.
const NV_CHUNK: usize = 240;

/// `BDB_ADD_INSTALLCODE` formats: the code with its CRC, or the key derived from it.
const INSTALL_CODE_AND_CRC: u8 = 1;
const DERIVED_KEY: u8 = 2;

impl ZnpFront {
    /// The response's data.
    pub(super) fn request(&mut self, mesh: &mut Mesh, request: Request) -> Vec<u8> {
        match self.nv_request(mesh, request) {
            Ok(data) => data,
            Err(request) => match self.info_request(mesh, request) {
                Ok(data) => data,
                Err(request) => vec![self.status_request(mesh, request)],
            },
        }
    }

    fn nv_request(&mut self, mesh: &mut Mesh, request: Request) -> Result<Vec<u8>, Request> {
        let read = |item: Option<&[u8]>| {
            let Some(item) = item else {
                return vec![status::NV_OPER_FAILED, 0];
            };
            let mut v = vec![status::SUCCESS];
            v.put_u8_prefixed(item.get(..NV_CHUNK).unwrap_or(item));
            v
        };
        Ok(match request {
            Request::OsalNvItemInit { id, init, .. } => {
                if self.item(mesh, id).is_some() {
                    vec![status::SUCCESS]
                } else {
                    self.write_item(mesh, id, 0, &init);
                    vec![status::NV_ITEM_UNINIT]
                }
            }
            Request::OsalNvRead { id, offset } => {
                let item = self.item(mesh, id);
                read(
                    item.as_ref()
                        .map(|i| i.get(usize::from(offset)..).unwrap_or(&[])),
                )
            }
            Request::OsalNvWrite { id, offset, value } => {
                if self.item(mesh, id).is_none() {
                    return Ok(vec![status::NV_ITEM_UNINIT]);
                }
                self.write_item(mesh, id, usize::from(offset), &value);
                vec![status::SUCCESS]
            }
            Request::OsalNvDelete { id, .. } => {
                self.nv.remove(&id);
                vec![status::SUCCESS]
            }
            Request::OsalNvLength { id } => {
                let length = self.item(mesh, id).map_or(0, |v| v.len());
                let length = u16::try_from(length).unwrap_or(u16::MAX);
                length.to_le_bytes().to_vec()
            }
            Request::NvLength { sysid, item, sub } => {
                let length = self
                    .ex_item(mesh, (sysid, item, sub))
                    .map_or(0, |v| v.len());
                let length = u32::try_from(length).unwrap_or(u32::MAX);
                length.to_le_bytes().to_vec()
            }
            Request::NvRead {
                sysid,
                item,
                sub,
                offset,
                len,
            } => {
                let item = self.ex_item(mesh, (sysid, item, sub));
                read(item.as_ref().map(|item| {
                    let rest = item.get(usize::from(offset)..).unwrap_or(&[]);
                    rest.get(..usize::from(len)).unwrap_or(rest)
                }))
            }
            Request::NvWrite {
                sysid,
                item,
                sub,
                offset,
                value,
            } => vec![self.write_ex_item(mesh, (sysid, item, sub), usize::from(offset), &value)],
            other => return Err(other),
        })
    }

    /// The requests that are answered with more than a status.
    fn info_request(&mut self, mesh: &mut Mesh, request: Request) -> Result<Vec<u8>, Request> {
        Ok(match request {
            Request::SysReset { .. } => Vec::new(),
            // MT capabilities
            Request::SysPing => vec![0x59, 0x06],
            Request::SysVersion => {
                let mut v = vec![2, self.product, 2, 7, 1];
                v.put_u32(20_230_507);
                v
            }
            Request::SetTxPower { dbm } => dbm.to_le_bytes().to_vec(),
            Request::UtilGetDeviceInfo => {
                let mut v = vec![status::SUCCESS];
                v.put_ieee(mesh.ieee());
                v.put_u16(if mesh.up { 0x0000 } else { 0xFFFE });
                // coordinator, router and end device capable; no associated devices
                v.put_bytes(&[0x07, self.state, 0]);
                v
            }
            Request::ZdoExtNwkInfo => self.network_info(mesh),
            Request::ZdoExtFindGroup { endpoint, group } => {
                if mesh.groups.contains(&(group, endpoint)) {
                    let mut v = vec![status::SUCCESS];
                    v.put_u16(group);
                    // no name
                    v.put_u8(0);
                    v
                } else {
                    vec![status::FAILURE]
                }
            }
            other => return Err(other),
        })
    }

    fn status_request(&mut self, mesh: &mut Mesh, request: Request) -> u8 {
        match request {
            Request::ZdoSetLinkKey { ieee, key, .. } => {
                self.link_keys.insert(ieee, key);
            }
            Request::ZdoNwkDiscovery { channel_mask, .. } => discover(mesh, channel_mask),
            Request::ZdoSendData {
                destination,
                tsn,
                cluster,
                data,
            } => return self.send_zdo(mesh, destination, tsn, cluster, &data),
            Request::ZdoMgmtPermitJoin {
                destination,
                duration,
                ..
            } => return self.permit_join(mesh, destination, duration),
            Request::ZdoMgmtNwkUpdate {
                destination,
                channel_mask,
                scan_duration,
                ..
            } => {
                let mut data = Vec::new();
                data.put_u32(channel_mask);
                data.put_u8(scan_duration);
                return self.send_zdo(mesh, destination, 0, MGMT_NWK_UPDATE_REQ, &data);
            }
            Request::ZdoMsgCbRegister { cluster } => self.zdo_callbacks |= cluster == 0xFFFF,
            Request::ZdoStartupFromApp { .. } => return self.start(mesh),
            Request::BdbSetTcRequireKeyExchange { required } => {
                self.require_key_exchange = required;
            }
            Request::BdbSetJoinUsesInstallCodeKey { required } => {
                mesh.install_code_only = required;
                mesh.well_known_ok = !required;
            }
            Request::BdbAddInstallCode { format, ieee, code } => {
                return add_install_code(mesh, format, ieee, &code);
            }
            Request::BdbStartCommissioning { mode } => {
                if mode & ids::commissioning::FORMATION != 0 {
                    return self.form(mesh);
                }
            }
            Request::BdbSetChannel {
                primary,
                channel_mask,
            } => {
                if primary {
                    self.primary_mask = channel_mask;
                }
            }
            Request::ZdoExtAddGroup {
                endpoint, group, ..
            } => {
                let membership = (group, endpoint);
                let registered = mesh.endpoints.iter().any(|e| e.endpoint == endpoint);
                if !registered || mesh.groups.contains(&membership) {
                    return status::FAILURE;
                }
                mesh.groups.push(membership);
            }
            Request::SetAllowRejoinTcPolicy { .. } => {}
            // a firmware built without `INTER_PAN`: no Touchlink
            Request::AfInterPanCtl { .. } => return status::FAILURE,
            other => return self.af_request(mesh, other),
        }
        status::SUCCESS
    }

    fn af_request(&mut self, mesh: &mut Mesh, request: Request) -> u8 {
        match request {
            Request::AfRegister {
                endpoint,
                profile,
                device_id,
                input_clusters,
                output_clusters,
                ..
            } => {
                let new = mesh.register(CoordinatorEndpoint {
                    endpoint,
                    profile_id: profile,
                    device_id,
                    input_clusters,
                    output_clusters,
                });
                if new {
                    status::SUCCESS
                } else {
                    DUPLICATE_ENDPOINT
                }
            }
            Request::AfDataRequest {
                destination,
                destination_endpoint,
                source_endpoint,
                cluster,
                trans_id,
                data,
                ..
            } => {
                let af = AfData {
                    source_endpoint,
                    destination_endpoint,
                    cluster,
                    trans_id,
                    data,
                };
                self.send_af(mesh, (addr_mode::SHORT, u64::from(destination)), af)
            }
            Request::AfDataRequestExt {
                addr_mode,
                destination,
                destination_endpoint,
                source_endpoint,
                cluster,
                trans_id,
                data,
                ..
            } => {
                let af = AfData {
                    source_endpoint,
                    destination_endpoint,
                    cluster,
                    trans_id,
                    data,
                };
                self.send_af(mesh, (addr_mode, destination), af)
            }
            _ => status::FAILURE,
        }
    }
}

fn add_install_code(mesh: &mut Mesh, format: u8, ieee: Ieee, code: &[u8]) -> u8 {
    let key = match format {
        INSTALL_CODE_AND_CRC => install_code::key(code),
        DERIVED_KEY => <[u8; 16]>::try_from(code).ok().map(Key),
        _ => None,
    };
    let Some(key) = key else {
        return status::FAILURE;
    };
    mesh.join_keys.insert(ieee, key);
    mesh.schedule_joins();
    status::SUCCESS
}
