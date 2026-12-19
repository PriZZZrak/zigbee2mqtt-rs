//! `fp400NativeZones()`: the zones the sensor has, created, changed and removed with the
//! commands of its 0xFC0A cluster. Their endpoints report as [`super::reporting`] shares the
//! entries out, the rest is polled.

use std::sync::Arc;

use anyhow::{Result, bail};
use serde_json::{Value as Json, json};

use super::reporting::{bound_to, reported, share, up_to_date, with_zones};
use super::room::every_minute;
use super::{CONFIG, OCCUPANCY, RADAR, ROOM, ZONES, bytes, command, optional, read};
use crate::action::{ContinuationCx, ReadThen};
use crate::converters::fz;
use crate::exposes::{Expose, access};
use crate::utils::to_number;
use crate::{
    Action, Extend, Fields, Payload, Poll, REPORT, SetMeta, SetResult, ToZigbee, ZclAction,
    number_json,
};
use protocol::js;
use protocol::js::buffer::{hex, hex_decode};
use protocol::zcl::dt;

/// The bytes of a zone's cells.
const CELLS: usize = 40;

/// `fp400DecodeZones`: the zones of the list, if each is whole.
fn zones(value: &Json) -> Option<Vec<Json>> {
    let zone = |record: &Json| {
        let [id, kind, cells, enabled, ..] = &record.as_array()?[..] else {
            return None;
        };
        let field = |field: &'_ Json, data_type: u8| {
            let typed = field.get("elmType") == Some(&json!(data_type));
            typed.then(|| field.get("elmVal").cloned()).flatten()
        };
        field(kind, dt::ENUM8)?;
        let cells = bytes(&field(cells, dt::OCTET_STR)?).filter(|c| c.len() == CELLS)?;
        Some(json!({
            "zone_id": field(id, dt::UINT8)?,
            "mask_hex": hex(&cells),
            "enabled": js::truthy(&field(enabled, dt::BOOL)?),
        }))
    };
    value.as_array()?.iter().map(zone).collect()
}

fn read_zones() -> ZclAction {
    read(ROOM, CONFIG, &["zones"])
}

/// `zoneCommand`, and `then` with the status the sensor answers with.
fn zone_command(
    name: &str,
    params: Json,
    then: impl Fn(u64) -> Result<Vec<Action>> + Send + Sync + 'static,
) -> Action {
    let command = command(CONFIG, name, params);
    ReadThen::with_cx(Some(command), move |cx: &ContinuationCx| {
        let status = cx.values.get_u64("status").unwrap_or_default();
        Ok(SetResult::from(then(status)?))
    })
    .into()
}

fn remove(key: &str, value: &Json, _: &SetMeta) -> Result<SetResult> {
    let id = number_json(to_number(value, Some(key))?);
    let zone = js::string(value);
    let removed = zone_command("removeZone", json!({"zoneId": id}), move |status| {
        if status != 0 {
            bail!("Removing zone {zone} failed (status {status})");
        }
        // the change is made, so a failed read doesn't matter
        Ok(vec![optional(read_zones())])
    });
    Ok(SetResult::from(removed))
}

/// Changes a zone the sensor has, else creates it.
fn set(_: &str, value: &Json, _: &SetMeta) -> Result<SetResult> {
    let cells = hex_decode(value["mask_hex"].as_str().unwrap_or_default());
    if cells.len() != CELLS {
        bail!("mask_hex must be 80 hexadecimal characters");
    }
    let id = to_number(&value["zone_id"], Some("zone_id"))?;
    let enabled = value.get("enabled").is_none_or(js::truthy);
    // the sensor rejects the zone type unless it is an enum8
    let params = json!({"zone": [
        {"elmType": dt::UINT8, "elmVal": number_json(id)},
        {"elmType": dt::ENUM8, "elmVal": 0},
        {"elmType": dt::OCTET_STR, "elmVal": cells},
        {"elmType": dt::BOOL, "elmVal": u8::from(enabled)},
    ]});
    let zone = js::string(&value["zone_id"]);
    let done = |()| vec![optional(read_zones())];
    let changed = zone_command("updateZone", params.clone(), move |status| {
        if status == 0 {
            return Ok(done(()));
        }
        let zone = zone.clone();
        let created = zone_command("appendZone", params.clone(), move |status| {
            if status != 0 {
                bail!("Setting zone {zone} failed (status {status})");
            }
            Ok(done(()))
        });
        Ok(vec![created])
    });
    Ok(SetResult::from(changed))
}

fn exposes() -> Vec<Expose> {
    let zone = Expose::composite("zone", "zone", access::STATE)
        .with_feature(Expose::numeric("zone_id", access::STATE))
        .with_feature(Expose::text("mask_hex", access::STATE))
        .with_feature(Expose::binary(
            "enabled",
            access::STATE,
            json!(true),
            json!(false),
        ));
    let id = |name: &str| {
        Expose::numeric(name, access::SET)
            .with_value_min(json!(1))
            .with_value_max(json!(8))
    };
    let mask = Expose::text("mask_hex", access::SET)
        .with_description("Cells of the zone as 80 hexadecimal characters, as in the area masks");
    vec![
        Expose::list("native_zones", access::STATE_GET, zone).with_description(
            "Zones the sensor has, also those made in the Aqara app, as native_zone takes them",
        ),
        Expose::composite("native_zone", "native_zone", access::SET)
            .with_feature(id("zone_id"))
            .with_feature(mask)
            .with_feature(Expose::binary(
                "enabled",
                access::SET,
                json!(true),
                json!(false),
            ))
            .with_category("config")
            .with_description("Create a zone, or change one the sensor has"),
        id("native_zone_remove")
            .with_category("config")
            .with_description("Remove a zone"),
    ]
}

/// The first extend of `fp400NativeZones()`: the zones themselves.
pub fn native_zones() -> Extend {
    let list = Arc::new(|msg: &crate::ZclMessage, _: &crate::Meta| {
        // a cut list would read as zones gone: only a whole one is published
        let zones = zones(msg.data.get("zones")?)?;
        (msg.endpoint == ROOM)
            .then(|| Payload::from_iter([("native_zones".to_string(), json!(zones))]))
    });
    Extend {
        exposes: exposes(),
        from_zigbee: vec![fz(CONFIG, REPORT, vec![], list)],
        to_zigbee: vec![
            ToZigbee::new(["native_zones"]).get_actions(vec![read_zones().into()]),
            ToZigbee::new(["native_zone_remove"]).on_set(remove),
            ToZigbee::new(["native_zone"]).on_set(set),
        ],
        ..Default::default()
    }
}

/// The zone endpoints the list was read for last (`globalStore` `fp400_listed_zones`).
const LISTED: &str = "fp400_listed_zones";

/// The poll of `fp400NativeZones()`: shares the reporting out again and reads the zone list
/// when zones were created or removed (here or in the Aqara app), and reads the values of each
/// zone endpoint.
pub fn zones_poll() -> Extend {
    let poll = with_zones(|zones, cx| {
        let device = cx.meta.device;
        let mut actions = vec![];
        if let Some(zones) = zones {
            if !up_to_date(device, &zones) {
                if bound_to(device, cx.coordinator) {
                    actions.extend(share(device, Some(zones.clone())));
                } else {
                    tracing::debug!(
                        "FP400 '{}': no binding to the coordinator, the zones are polled",
                        device.ieee_addr
                    );
                }
            }
            // not read again every minute when it fails
            let changed =
                (cx.meta.store).with(device.ieee_addr, LISTED, |listed: &mut Option<Vec<u8>>| {
                    let before = listed.replace(zones.clone());
                    before.as_ref() != Some(&zones)
                });
            if changed {
                actions.push(optional(read_zones()));
            }
        }
        actions.push(Action::for_device(|device, _, _| {
            let reported = reported(device);
            let mut reads = vec![];
            for id in ZONES {
                reads.push(optional(read(id, RADAR, &["zoneId", "humanCount"])));
                if !reported.contains(&id) {
                    let occupancy = ZclAction::read(OCCUPANCY, ["occupancy"]).endpoint(id);
                    reads.push(optional(occupancy));
                }
            }
            reads
        }));
        actions
    });
    let poll: Poll = every_minute(poll);
    Extend {
        poll: vec![poll],
        ..Default::default()
    }
}
