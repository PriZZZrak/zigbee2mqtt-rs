//! Aqara FP400, a presence sensor: room presence on endpoint 1, light on 2, its own detection
//! zones on 3-10. `fp400Room()`, `fp400Areas()` and `fp400NativeZones()`; the plain attributes
//! are in its script.

mod areas;
mod frames;
mod reporting;
mod room;
mod zones;

use super::MANUFACTURER_CODE;
use crate::{Action, EndpointSelector, Extend, ZclAction};
use serde_json::Value as Json;

pub use areas::areas as fp400_areas;
pub use room::room as fp400_room;
pub use zones::{native_zones as fp400_native_zones, zones_poll as fp400_zones_poll};

const CONFIG: &str = "aqaraFp400Config";
const RADAR: &str = "aqaraFp400Radar";
const LOCATION: &str = "aqaraFp400Location";
const OCCUPANCY: &str = "msOccupancySensing";
const ILLUMINANCE: &str = "msIlluminanceMeasurement";

/// The endpoint of the room.
const ROOM: u8 = 1;
/// The endpoint of the light sensor.
const LIGHT: u8 = 2;
/// `FP400_ZONE_ENDPOINTS`
const ZONES: std::ops::RangeInclusive<u8> = 3..=10;

/// `device.getEndpoint(endpoint).read(cluster, attributes, {manufacturerCode})`
fn read(endpoint: u8, cluster: &str, attributes: &[&str]) -> ZclAction {
    ZclAction::read(cluster, attributes.iter().copied())
        .endpoint(endpoint)
        .manufacturer(MANUFACTURER_CODE)
}

/// `device.getEndpoint(1).command(cluster, command, params, {manufacturerCode})`
fn command(cluster: &str, command: &str, params: Json) -> ZclAction {
    ZclAction::named_command(cluster, command, params)
        .endpoint(ROOM)
        .manufacturer(MANUFACTURER_CODE)
}

fn optional(request: ZclAction) -> Action {
    Action::Optional(Box::new(request.into()))
}

/// The bytes of an octet string.
fn bytes(value: &Json) -> Option<Vec<u8>> {
    serde_json::from_value(value.clone()).ok()
}

/// `fp400FromRoom(extend)`: `extend` for endpoint 1 only. The zones' endpoints repeat some of
/// its clusters; its configure looks for a cluster on endpoint 1.
pub fn fp400_from_room(mut extend: Extend) -> Extend {
    for converter in &mut extend.from_zigbee {
        if let Some(convert) = converter.native().cloned() {
            *converter = (converter.clone()).with_convert(move |msg, meta| {
                (msg.endpoint == ROOM).then(|| convert(msg, meta)).flatten()
            });
        }
    }
    for action in &mut extend.configure {
        if let Action::ForEachEndpoint { endpoints, .. } = action
            && let EndpointSelector::InputCluster(cluster) = endpoints
        {
            *endpoints = EndpointSelector::InputClusterOn(ROOM, std::mem::take(cluster));
        }
    }
    extend
}
