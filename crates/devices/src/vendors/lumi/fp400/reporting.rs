//! Who reports and who is polled: the FP400's reporting table has five entries, for the room
//! (its `occupancy` extend), the light sensor and the zones it has.

use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::json;

use super::{ILLUMINANCE, LIGHT, OCCUPANCY, RADAR, ROOM, ZONES, read};
use crate::action::{ContinuationCx, ReadThen, ReportingItem};
use crate::vendors::lumi::helpers::set_meta;
use crate::{Action, Fields, SetResult, ZclAction};
use model::database::{BindTarget, DeviceRecord};
use protocol::types::Ieee;

/// `device.meta.fp400ReportedEndpoints`: the endpoints whose reporting is configured.
const REPORTED: &str = "fp400ReportedEndpoints";
/// `device.meta.fp400ReportingZones`: the zones' endpoints when it was configured.
const REPORTING_ZONES: &str = "fp400ReportingZones";

fn endpoints_in(device: &DeviceRecord, key: &str) -> Option<Vec<u8>> {
    serde_json::from_value(device.meta.get(key)?.clone()).ok()
}

/// The endpoints that report; the others are polled.
pub(super) fn reported(device: &DeviceRecord) -> Vec<u8> {
    endpoints_in(device, REPORTED).unwrap_or_default()
}

/// Whether `zones` are those the reporting was configured for.
pub(super) fn up_to_date(device: &DeviceRecord, zones: &[u8]) -> bool {
    endpoints_in(device, REPORTING_ZONES).is_some_and(|z| z == zones)
}

/// `fp400ReadZoneEndpoints`, and `then` with the zone endpoints that carry a zone (`None`:
/// unknown).
pub(super) fn with_zones(
    then: impl Fn(Option<Vec<u8>>, &ContinuationCx) -> Vec<Action> + Send + Sync + 'static,
) -> Action {
    let list = read(ROOM, RADAR, &["childEndpointList"]);
    ReadThen::with_cx(Some(list), move |cx| {
        let listed = cx.values.get_array("childEndpointList");
        let zones = listed.map(|l| ZONES.filter(|id| l.contains(&json!(id))).collect());
        Ok(SetResult::from(then(zones, cx)))
    })
    .optional()
    .into()
}

/// `fp400CoordinatorEndpoint`: whether the sensor reports to the coordinator.
pub(super) fn bound_to(device: &DeviceRecord, coordinator: Ieee) -> bool {
    let mut binds = device.endpoints.values().flat_map(|e| &e.binds);
    binds.any(|b| matches!(b.target, BindTarget::Endpoint { ieee, .. } if ieee == coordinator))
}

fn occupancy_reporting(endpoint: u8, max: u16) -> ZclAction {
    let item = ReportingItem::new("occupancy", 0, max, json!(0));
    ZclAction::configure_reporting(OCCUPANCY, item).endpoint(endpoint)
}

fn bind(endpoint: u8, cluster: &str) -> Action {
    Action::Zcl(ZclAction::Bind {
        endpoint: Some(endpoint),
        cluster: cluster.into(),
        to: None,
    })
}

/// `fp400ShareReporting`: the reporting of the light sensor and the zones on `zones`, after
/// that of endpoints that no longer carry one is stopped; what gets no entry is polled. With
/// `zones` unknown, the zones' entries stay as they are.
pub(super) fn share(device: &DeviceRecord, zones: Option<Vec<u8>>) -> Vec<Action> {
    let mut before = reported(device);
    before.retain(|id| ZONES.contains(id));
    let mut actions = vec![];
    if let Some(zones) = &zones {
        for id in before.iter().filter(|id| !zones.contains(id)) {
            let stop = occupancy_reporting(*id, 0xffff);
            actions.push(super::optional(stop));
        }
        before.clear();
    }
    let reported = Arc::new(Mutex::new(before));
    let mut report = |endpoint: u8, cluster: &str, configure: ZclAction| {
        let reported = reported.clone();
        let configured = Action::computed(move |_| {
            reported.lock().push(endpoint);
            vec![]
        });
        actions.push(Action::Try {
            actions: vec![bind(endpoint, cluster), configure.into(), configured],
            fallback: vec![],
        });
    };
    let light = ReportingItem::new("measuredValue", 10, 3600, json!(5));
    let light = ZclAction::configure_reporting(ILLUMINANCE, light).endpoint(LIGHT);
    report(LIGHT, ILLUMINANCE, light);
    for id in zones.iter().flatten() {
        report(*id, OCCUPANCY, occupancy_reporting(*id, 3600));
    }
    actions.push(Action::computed(move |_| {
        let mut saved = vec![set_meta(REPORTED, json!(*reported.lock()))];
        saved.extend((zones.as_ref()).map(|zones| set_meta(REPORTING_ZONES, json!(zones))));
        saved
    }));
    actions
}
