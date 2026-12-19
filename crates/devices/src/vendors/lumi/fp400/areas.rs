//! `fp400Areas()`: the entry / exit, interference and monitoring areas as 80 hexadecimal
//! characters (20 rows of 16 cells of 50 cm, a bit each), and `spatial_learning`.

use std::sync::Arc;

use anyhow::bail;
use serde_json::{Value as Json, json};

use super::super::MANUFACTURER_CODE;
use super::{CONFIG, ROOM, bytes, command, read};
use crate::converters::fz;
use crate::exposes::{Expose, access};
use crate::{Action, Extend, Payload, REPORT, SetResult, ToZigbee, ZclAction};
use protocol::js::buffer::{hex, hex_decode};

/// The key, attribute and description of each area.
const AREAS: [(&str, &str, &str); 3] = [
    (
        "entry_exit_mask_hex",
        "entryExitRegion",
        "Entrances and exits: targets are picked up and dropped faster here",
    ),
    (
        "interference_mask_hex",
        "interferenceRegion",
        "Interference sources (a fan, a curtain): movement here is ignored",
    ),
    (
        "edge_mask_hex",
        "monitoringRegion",
        "Cells outside the monitored area: everything here is ignored",
    ),
];

/// `/^[0-9a-fA-F]{80}$/`
fn mask(value: &Json) -> Option<&str> {
    let mask = value.as_str()?;
    (mask.len() == 80 && mask.bytes().all(|b| b.is_ascii_hexdigit())).then_some(mask)
}

fn area(key: &'static str, attribute: &'static str, description: &str) -> Extend {
    let expose = Expose::text(key, access::ALL)
        .with_category("config")
        .with_description(&format!(
            "{description} (80 hexadecimal characters, one bit per cell)"
        ));
    let report = Arc::new(move |msg: &crate::ZclMessage, _: &crate::Meta| {
        let mask = bytes(msg.data.get(attribute)?)?;
        let state = json!(format!("{:0<80}", hex(&mask)));
        (msg.endpoint == ROOM).then(|| Payload::from_iter([(key.to_string(), state)]))
    });
    let converter = ToZigbee::new([key])
        .on_set(move |key, value, _| {
            let Some(mask) = mask(value) else {
                bail!("{key} must be 80 hexadecimal characters");
            };
            let attributes = vec![(attribute.into(), None, json!(hex_decode(mask)))];
            let write = ZclAction::write(CONFIG, attributes)
                .endpoint(ROOM)
                .manufacturer(MANUFACTURER_CODE);
            Ok(SetResult {
                actions: vec![write.into()],
                state: Payload::from_iter([(key.to_string(), json!(mask.to_lowercase()))]),
            })
        })
        .get_actions(vec![read(ROOM, CONFIG, &[attribute]).into()]);
    Extend {
        exposes: vec![expose],
        from_zigbee: vec![fz(CONFIG, REPORT, vec![], report)],
        to_zigbee: vec![converter],
        ..Default::default()
    }
}

pub fn areas() -> Extend {
    let learning = Expose::enumeration("spatial_learning", access::SET, vec![json!("start")])
        .with_category("config")
        .with_description("Have the sensor learn the empty room; keep everyone out");
    let learn = ToZigbee::new(["spatial_learning"]).on_set(|_, _, _| {
        let learn = command(CONFIG, "startLearning", json!({}));
        Ok(Action::from(learn).into())
    });
    let mut extend = Extend::default();
    for (key, attribute, description) in AREAS {
        let area = area(key, attribute, description);
        extend.exposes.extend(area.exposes);
        extend.from_zigbee.extend(area.from_zigbee);
        extend.to_zigbee.extend(area.to_zigbee);
    }
    extend.exposes.push(learning);
    extend.to_zigbee.push(learn);
    extend
}
