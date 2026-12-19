//! `fp400Room()`: what endpoint 1 has besides plain attributes.

use std::sync::Arc;

use serde_json::json;

use super::super::MANUFACTURER_CODE;
use super::reporting::{reported, share, with_zones};
use super::{
    ILLUMINANCE, LIGHT, LOCATION, OCCUPANCY, RADAR, ROOM, command, frames, optional, read,
};
use crate::converters::fz;
use crate::exposes::{Expose, access};
use crate::utils::date_now;
use crate::{
    Action, Extend, Fields, FromZigbee, FzImpl, MessageType, Payload, Poll, REPORT, ToZigbee,
    ZclAction, ZclOptions,
};
use protocol::zcl::dt;

const BOUNDS: &str = "absence_timeout_bounds";
/// The attribute of [`OCCUPANCY`] with them: a structure.
const BOUNDS_ATTRIBUTE: &str = "4";

fn bounds_expose() -> Expose {
    let seconds = |name: &str| Expose::numeric(name, access::STATE).with_unit("s");
    Expose::composite(BOUNDS, BOUNDS, access::STATE_GET)
        .with_feature(seconds("minimum"))
        .with_feature(seconds("maximum"))
        .with_feature(seconds("default"))
        .with_category("diagnostic")
        .with_description(
            "Absence timeout limits the sensor reports; it accepts 0 even though it reports a \
             minimum of 10 s",
        )
}

fn bounds() -> FromZigbee {
    let convert = Arc::new(|msg: &crate::ZclMessage, _: &crate::Meta| {
        let [minimum, maximum, default, ..] = &msg.data.get_array(BOUNDS_ATTRIBUTE)?[..] else {
            return None;
        };
        let value = |field: &serde_json::Value| field.get("elmVal").cloned();
        let bounds = json!({
            "minimum": value(minimum), "maximum": value(maximum), "default": value(default),
        });
        (msg.endpoint == ROOM).then(|| Payload::from_iter([(BOUNDS.to_string(), bounds)]))
    });
    fz(OCCUPANCY, REPORT, vec![], convert)
}

/// The values in the sensor's 0x8A frames, for the definition's converters of reports.
fn attribute_sync(cluster: &str) -> FromZigbee {
    FromZigbee {
        cluster: cluster.into(),
        types: vec![MessageType::Raw],
        options: vec![],
        convert: FzImpl::Decode(frames::attribute_sync),
    }
}

/// When positions were published last, and how many (`globalStore` `fp400_targets`).
const PUBLISHED: &str = "fp400_targets";

fn tracking_option() -> Expose {
    Expose::binary("tracking", access::SET, json!(true), json!(false)).with_description(
        "Ask the sensor for the positions of the people it tracks and publish them, at most once \
         a second (default false)",
    )
}

fn targets_expose() -> Expose {
    let position = |name: &str, description: &str| {
        Expose::numeric(name, access::STATE)
            .with_unit("cm")
            .with_description(description)
    };
    let zone = Expose::numeric("zone", access::STATE)
        .with_description("Native zone the target is in, 0 when in none");
    let target = Expose::composite("target", "target", access::STATE)
        .with_feature(Expose::numeric("id", access::STATE))
        .with_feature(position(
            "x",
            "Sideways from the sensor, negative to its left",
        ))
        .with_feature(position("y", "Distance ahead of the sensor"))
        .with_feature(zone);
    Expose::list("targets", access::STATE, target).with_description(
        "Positions of the people (and pets) the sensor tracks, while the tracking option is on",
    )
}

/// The targets, at most once a second, but a new number of them at once.
fn targets() -> FromZigbee {
    let convert = Arc::new(|msg: &crate::ZclMessage, meta: &crate::Meta| {
        if msg.endpoint != ROOM || meta.options.get_bool("tracking") != Some(true) {
            return None;
        }
        let targets = frames::targets(msg)?;
        let (now, ieee) = (date_now(), meta.device.ieee_addr);
        let due = (meta.store).with(ieee, PUBLISHED, |last: &mut Option<(u64, usize)>| {
            let skip = last.is_some_and(|(time, count)| {
                count == targets.len() && now.saturating_sub(time) < 1000
            });
            if !skip {
                *last = Some((now, targets.len()));
            }
            !skip
        });
        due.then(|| Payload::from_iter([("targets".to_string(), json!(targets))]))
    });
    fz(
        LOCATION,
        [MessageType::Raw],
        vec![tracking_option()],
        convert,
    )
}

/// The values the sensor sends only now and then, and the light when it isn't reported.
fn poll() -> Poll {
    let reads = Action::for_device(|device, _, _| {
        let mut reads = vec![
            optional(read(ROOM, RADAR, &["humanCount"])),
            optional(read(ROOM, LOCATION, &["activityState"])),
        ];
        if !reported(device).contains(&LIGHT) {
            let light = ZclAction::read(ILLUMINANCE, ["measuredValue"]).endpoint(LIGHT);
            reads.push(optional(light));
        }
        reads
    });
    every_minute(reads)
}

/// The sensor sends positions for at most 3 minutes after it was asked to.
fn tracking_poll() -> Poll {
    every_minute(Action::computed(|cx| {
        let subscribe = command(LOCATION, "subscribeLocationData", json!({"timeout": 180}));
        let on = cx.meta.options.get_bool("tracking") == Some(true);
        on.then(|| subscribe.into()).into_iter().collect()
    }))
}

pub(super) fn every_minute(action: Action) -> Poll {
    Poll {
        interval_secs: 60,
        option: None,
        actions: vec![action],
    }
}

/// What the Aqara hub writes when pairing (the sensor then reports the people count and the
/// installation status by itself), and the reporting.
fn configure() -> Vec<Action> {
    let paired = vec![("160".into(), Some(dt::UINT8), json!(1))];
    let paired = Action::WithOptions {
        options: ZclOptions {
            default_response: true,
            ..ZclOptions::default()
        },
        action: Box::new(
            ZclAction::write("64704", paired)
                .endpoint(ROOM)
                .manufacturer(MANUFACTURER_CODE),
        ),
    };
    vec![
        Action::Optional(Box::new(paired)),
        with_zones(|zones, cx| share(cx.meta.device, zones)),
    ]
}

/// The parts of `fp400Room()` after its plain attributes.
pub fn room() -> Extend {
    let mut from_zigbee = vec![bounds()];
    from_zigbee.extend(frames::synced_clusters().map(attribute_sync));
    from_zigbee.push(targets());
    let read_bounds = ZclAction::read(OCCUPANCY, [BOUNDS_ATTRIBUTE]).endpoint(ROOM);
    Extend {
        exposes: vec![bounds_expose(), targets_expose()],
        options: vec![tracking_option()],
        from_zigbee,
        to_zigbee: vec![ToZigbee::new([BOUNDS]).get_actions(vec![read_bounds.into()])],
        configure: configure(),
        poll: vec![poll(), tracking_poll()],
        ..Default::default()
    }
}
