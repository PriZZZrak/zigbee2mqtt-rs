//! Shelly Gen4: custom clusters on endpoint 239 (profile 0xC001), Wi-Fi setup and RPC
//! (`shellyModernExtend` of zigbee-herdsman-converters' shelly.ts).

mod cover;
mod inputs;
mod powerstrip;
mod presence;
mod presence_settings;
mod rpc;
mod wifi;
pub mod ws90;

pub use cover::window_covering;
pub use inputs::{
    fz_momentary_toggle_binding, fz_switch_input_type, fz_switch_inputs_events,
    fz_switch_inputs_scene_events, tz_momentary_toggle_binding, tz_switch_input_type,
};
pub use presence::presence_occupancy;
pub use rpc::{rpc_send, rpc_setup};
pub use wifi::wifi_setup;

use serde_json::{Value as Json, json};

use crate::{Action, CustomCluster, Extend, ZclAction, ZclOptions};
use protocol::zcl::dt;

/// `ZSpec.CUSTOM_SHELLY_PROFILE_ID`
pub const PROFILE: u16 = 0xc001;

/// `SHELLY_ENDPOINT_ID`
pub const ENDPOINT: u8 = 239;

/// `Zcl.ManufacturerCode.SHELLY`
pub const MANUFACTURER_CODE: u16 = 0x1490;

pub const RPC_CLUSTER: &str = "shellyRPCCluster";

pub const WIFI_CLUSTER: &str = "shellyWiFiSetupCluster";

/// RPC messages are written in chunks of this many characters
pub(crate) const RPC_CHUNK: usize = 40;

/// `shellyModernExtend.shellyCustomClusters()`
pub fn custom_clusters() -> Extend {
    let attribute = |id: u16, ty: u8| json!({"ID": id, "type": ty, "write": true});
    let string = |id: u16| attribute(id, dt::CHAR_STR);
    let max = |id: u16, ty: u8, max: u32| json!({"ID": id, "type": ty, "write": true, "max": max});
    Extend {
        custom_clusters: vec![
            CustomCluster::from_herdsman(json!({
                "name": RPC_CLUSTER,
                "ID": 0xfc01,
                "manufacturerCode": MANUFACTURER_CODE,
                "attributes": {
                    "data": string(0x0000),
                    "txCtl": max(0x0001, dt::UINT32, u32::MAX),
                    "rxCtl": max(0x0002, dt::UINT32, u32::MAX),
                },
                "commands": {},
                "commandsResponse": {},
            })),
            CustomCluster::from_herdsman(json!({
                "name": WIFI_CLUSTER,
                "ID": 0xfc02,
                "manufacturerCode": MANUFACTURER_CODE,
                "attributes": {
                    "status": string(0x0000),
                    "ip": string(0x0001),
                    "actionCode": max(0x0002, dt::UINT8, 0xff),
                    "dhcp": attribute(0x0003, dt::BOOL),
                    "enabled": attribute(0x0004, dt::BOOL),
                    "ssid": string(0x0005),
                    "password": string(0x0006),
                    "staticIp": string(0x0007),
                    "netMask": string(0x0008),
                    "gateway": string(0x0009),
                    "nameServer": string(0x000a),
                },
                "commands": {},
                "commandsResponse": {},
            })),
        ],
        ..Default::default()
    }
}

/// An action on Shelly's endpoint with Shelly's profile (`SHELLY_OPTIONS`).
fn shelly(action: ZclAction) -> Action {
    Action::WithOptions {
        options: ZclOptions::profile(PROFILE),
        action: Box::new(action),
    }
}

pub(super) fn write(cluster: &str, attributes: Vec<(&str, Json)>) -> Action {
    shelly(
        ZclAction::write(
            cluster,
            attributes
                .into_iter()
                .map(|(a, v)| (a.to_string(), None, v))
                .collect(),
        )
        .endpoint(ENDPOINT),
    )
}

fn read(cluster: &str, attributes: &[&str]) -> Action {
    shelly(ZclAction::read(cluster, attributes.iter().copied()).endpoint(ENDPOINT))
}

/// The Wi-Fi state read through the setup cluster (`refresh` without RPC reads): failures
/// leave the previous state unchanged.
pub(crate) fn refresh() -> Vec<Action> {
    [
        write(WIFI_CLUSTER, vec![("actionCode", json!(0))]),
        read(WIFI_CLUSTER, &["status", "ip", "enabled", "dhcp", "ssid"]),
        read(WIFI_CLUSTER, &["staticIp", "netMask"]),
        read(WIFI_CLUSTER, &["gateway", "nameServer"]),
    ]
    .into_iter()
    .map(|a| Action::Optional(Box::new(a)))
    .collect()
}

/// `value === true || value === 1` (Shelly reports flags as booleans or numbers).
pub(crate) fn is_true_or_one(v: &Json) -> bool {
    v.as_bool().unwrap_or_else(|| v.as_f64() == Some(1.0))
}
