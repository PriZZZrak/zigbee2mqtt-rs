//! The keys: up to protocol 12 through `getKey` and the key table, from 13 on through the
//! security manager.

use zigbee_ezsp::ids::{ember_key_type, frame as fid, key_struct, key_type};
use zigbee_ezsp::types::{ApsKeyMetadata, KeyStruct, NetworkKeyInfo, SecManContext};
use zigbee_ezsp::{Command, ProtocolVersion, Response, Status};
use zigbee_primitives::{Ieee, Key};

use super::{EzspFront, INVALID_FRAME_ID};
use crate::mesh::Mesh;

/// SL_STATUS_INVALID_INDEX
const INVALID_INDEX: Status = Status {
    raw: 0x0027,
    legacy: false,
};
/// EMBER_TABLE_ENTRY_ERASED
const TABLE_ENTRY_ERASED: Status = Status {
    raw: 0x45,
    legacy: true,
};

/// Key commands from the other side of the protocol 13 split, which a real NCP does not know.
fn wrong_key_api(v: ProtocolVersion, command: &Command) -> bool {
    let sec_man = matches!(
        command,
        Command::ExportKey { .. }
            | Command::GetNetworkKeyInfo
            | Command::ExportLinkKeyByIndex { .. }
            | Command::ImportLinkKey { .. }
            | Command::ImportTransientKey { .. }
    );
    let legacy = matches!(
        command,
        Command::GetKey { .. }
            | Command::GetKeyTableEntry { .. }
            | Command::SetKeyTableEntry { .. }
            | Command::AddTransientLinkKey { .. }
    );
    (sec_man && !v.sec_man()) || (legacy && v.sec_man())
}

/// A key a joining device may use: the well-known one for everybody (EmberZNet's "any device" is
/// all ones), or an install code's.
fn add_transient_key(mesh: &mut Mesh, ieee: Ieee, key: Key) {
    if ieee == Ieee::UNSET {
        mesh.well_known_ok = key == Key::ZIGBEE_ALLIANCE_09;
    } else {
        mesh.join_keys.insert(ieee, key);
    }
    mesh.schedule_joins();
}

impl EzspFront {
    pub(super) fn key_command(
        &mut self,
        mesh: &mut Mesh,
        v: ProtocolVersion,
        command: Command,
    ) -> Result<Response, Command> {
        if wrong_key_api(v, &command) {
            return Ok(Response::InvalidCommand {
                reason: INVALID_FRAME_ID,
            });
        }
        let ok = Status::ok(v);
        let (frame_id, status) = match command {
            Command::SetInitialSecurityState { state } => {
                self.security = Some(state);
                (fid::SET_INITIAL_SECURITY_STATE, ok)
            }
            Command::ImportLinkKey { index, ieee, key } => {
                let stored = self.store_key(index, ieee, key);
                let status = if stored { Status::SL_OK } else { INVALID_INDEX };
                (fid::IMPORT_LINK_KEY, status)
            }
            Command::SetKeyTableEntry {
                index, ieee, key, ..
            } => {
                let stored = self.store_key(index, ieee, key);
                let status = if stored { ok } else { Status::fail(v) };
                (fid::SET_KEY_TABLE_ENTRY, status)
            }
            Command::EraseKeyTableEntry { index } => {
                self.key_table.remove(&u16::from(index));
                (fid::ERASE_KEY_TABLE_ENTRY, ok)
            }
            Command::ClearKeyTable => {
                self.key_table.clear();
                (fid::CLEAR_KEY_TABLE, ok)
            }
            Command::ImportTransientKey { ieee, key } => {
                add_transient_key(mesh, ieee, key);
                (fid::IMPORT_TRANSIENT_KEY, Status::SL_OK)
            }
            Command::AddTransientLinkKey { ieee, key } => {
                add_transient_key(mesh, ieee, key);
                (fid::ADD_TRANSIENT_LINK_KEY, ok)
            }
            Command::ClearTransientLinkKeys => {
                mesh.well_known_ok = false;
                mesh.join_keys.clear();
                let frame_id = fid::CLEAR_TRANSIENT_LINK_KEYS;
                return Ok(Response::Empty { frame_id });
            }
            other => return self.read_key(mesh, v, other),
        };
        Ok(Response::Status { frame_id, status })
    }

    fn store_key(&mut self, index: u8, ieee: Ieee, key: Key) -> bool {
        let index = u16::from(index);
        let fits = index < self.key_table_size;
        if fits {
            self.key_table.insert(index, (ieee, key));
        }
        fits
    }

    fn read_key(
        &self,
        mesh: &Mesh,
        v: ProtocolVersion,
        command: Command,
    ) -> Result<Response, Command> {
        let network = mesh.network.as_ref();
        let found = |found: bool| {
            if found {
                Status::SL_OK
            } else {
                Status::SL_NOT_FOUND
            }
        };
        Ok(match command {
            Command::ExportKey { context } => {
                let key = network.and_then(|n| match context.core_key_type {
                    key_type::NETWORK => Some(n.network_key),
                    key_type::TC_LINK => Some(n.tc_root),
                    _ => None,
                });
                Response::ExportKey {
                    status: found(key.is_some()),
                    key: key.unwrap_or_default(),
                    context,
                }
            }
            Command::GetNetworkKeyInfo => Response::GetNetworkKeyInfo {
                status: found(network.is_some()),
                info: network.map_or_else(NetworkKeyInfo::default, |n| NetworkKeyInfo {
                    network_key_set: true,
                    alternate_network_key_set: false,
                    network_key_sequence: n.key_sequence,
                    alternate_network_key_sequence: 0,
                    network_key_frame_counter: n.frame_counter,
                }),
            },
            Command::ExportLinkKeyByIndex { index } => {
                let entry = self.key_table.get(&u16::from(index));
                Response::ExportLinkKeyByIndex {
                    status: found(entry.is_some()),
                    context: entry.map_or_else(SecManContext::default, |(ieee, _)| SecManContext {
                        core_key_type: key_type::APP_LINK,
                        key_index: index,
                        ieee: *ieee,
                        ..Default::default()
                    }),
                    key: entry.map(|(_, key)| *key).unwrap_or_default(),
                    metadata: ApsKeyMetadata::default(),
                }
            }
            Command::GetKey { key_type } => {
                let key = network.and_then(|n| match key_type {
                    ember_key_type::CURRENT_NETWORK => Some(KeyStruct {
                        bitmask: key_struct::HAS_SEQUENCE_NUMBER
                            | key_struct::HAS_OUTGOING_FRAME_COUNTER,
                        key_type,
                        key: n.network_key,
                        outgoing_frame_counter: n.frame_counter,
                        sequence_number: n.key_sequence,
                        ..Default::default()
                    }),
                    ember_key_type::TRUST_CENTER_LINK => Some(KeyStruct {
                        key_type,
                        key: n.tc_root,
                        ..Default::default()
                    }),
                    _ => None,
                });
                Response::GetKey {
                    status: key.as_ref().map_or(Status::fail(v), |_| Status::ok(v)),
                    key: key.unwrap_or_default(),
                }
            }
            Command::GetKeyTableEntry { index } => {
                let entry = self.key_table.get(&u16::from(index));
                Response::GetKeyTableEntry {
                    status: entry.map_or(TABLE_ENTRY_ERASED, |_| Status::ok(v)),
                    key: entry.map_or_else(KeyStruct::default, |(ieee, key)| KeyStruct {
                        bitmask: key_struct::HAS_PARTNER_EUI64,
                        key_type: ember_key_type::APPLICATION_LINK,
                        key: *key,
                        partner: *ieee,
                        ..Default::default()
                    }),
                }
            }
            other => return Err(other),
        })
    }
}
