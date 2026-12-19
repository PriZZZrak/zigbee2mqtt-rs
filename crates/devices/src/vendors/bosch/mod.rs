//! Bosch (herdsman-converters `lib/bosch.ts`): what scripts can't express. The other extends are
//! Rhai, in `definitions/bosch/base/`.

mod weekly_schedule;

pub use weekly_schedule::ra_weekly_schedule;

use serde_json::json;

use crate::action::ContinuationCx;
use crate::{Action, CustomReadResponse, DeviceEvent, DeviceField, EventHook, Extend, ZclAction};

/// `Zcl.ManufacturerCode.ROBERT_BOSCH_GMBH` (`manufacturerOptions`)
pub const MANUFACTURER_CODE: u16 = 0x1209;

/// `device.meta` key of the clusters already renamed
const RENAMED_CLUSTERS: &str = "renamedClusters";

/// `boschGeneralExtend.handleZclVersionReadRequest()`: some devices rejoin the network again and
/// again unless the coordinator answers their read of `zclVersion` like Bosch's controller does.
pub fn handle_zcl_version_read_request() -> Extend {
    Extend {
        read_response: Some(CustomReadResponse::ZclVersion),
        ..Default::default()
    }
}

/// `boschGeneralExtend.handleRenamedCustomCluster(old, new)`: once per device, reads the
/// attributes of the cluster `new` that aren't cached yet: the exposes depend on them, and
/// `database.db` may hold them under the cluster's former name `old`.
pub fn handle_renamed_custom_cluster(old: &str, new: &str) -> Extend {
    let (old, new) = (old.to_string(), new.to_string());
    let steps = Action::computed(move |cx| read_renamed_cluster(cx, &old, &new));
    Extend {
        on_event: vec![EventHook {
            events: vec![DeviceEvent::Start],
            actions: vec![steps],
            ..Default::default()
        }],
        ..Default::default()
    }
}

fn read_renamed_cluster(cx: &ContinuationCx, old: &str, new: &str) -> Vec<Action> {
    let device = cx.meta.device;
    let mut renamed = (device.meta.get(RENAMED_CLUSTERS))
        .and_then(|r| r.as_array().cloned())
        .unwrap_or_default();
    if renamed.contains(&json!(old)) {
        return vec![];
    }
    let cluster = cx.clusters.custom.iter().find(|c| c.name == new);
    let mut actions = vec![];
    for (id, ep) in &device.endpoints {
        // herdsman's `endpoint.clusters` are the ones with cached attributes
        if !ep.clusters.contains_key(new) {
            continue;
        }
        let missing = (cluster.iter())
            .flat_map(|c| &c.attributes)
            .filter(|a| ep.cached_attribute(new, &a.name).is_none());
        actions.extend(missing.map(|a| {
            let read = ZclAction::read(new, [&a.name]).endpoint(*id);
            Action::Optional(Box::new(read.into()))
        }));
    }
    actions.push(Action::ExposesChanged);
    renamed.push(json!(old));
    actions.push(Action::set_device_field(
        DeviceField::Meta(RENAMED_CLUSTERS.into()),
        renamed,
    ));
    actions
}
