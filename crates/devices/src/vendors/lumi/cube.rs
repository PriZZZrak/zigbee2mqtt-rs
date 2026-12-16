//! CTP-R01 (Cube T1 Pro): the soft switch of its operation mode (`lumi_cube_operation_mode`).
//! The cube only listens right after it reports, so `/set` keeps the new mode and the next
//! `0x00F7` report writes it (herdsman's `opModeSwitchTask` in `globalStore`).

use serde_json::Value as Json;

use super::MANUFACTURER_CODE;
use crate::utils::{get_from_lookup, table};
use crate::{Action, Meta, Payload, PayloadExt, SetResult, ToZigbee, ZclAction};
use protocol::zcl::dt;

const STORE: &str = "lumi_cube_operation_mode";

/// `lumi_cube_operation_mode`: the mode is written when the cube next reports. Like herdsman
/// the value is only checked then: an unknown one is never written, and stays pending.
pub fn tz_cube_operation_mode() -> ToZigbee {
    ToZigbee::new(["operation_mode"]).on_set(|_, value, set| {
        let meta = &set.meta;
        meta.store
            .with(meta.device.ieee_addr, STORE, |s: &mut Option<Json>| {
                *s = Some(value.clone());
            });
        tracing::info!("Now give your cube a forceful throw motion (Careful not to drop it)!");
        Ok(SetResult::default())
    })
}

/// Whether a switch of the operation mode waits for the next report.
pub(super) fn switch_pending(meta: &Meta) -> bool {
    meta.store
        .get(meta.device.ieee_addr, STORE, |s: &Option<Json>| s.is_some())
        .unwrap_or(false)
}

/// The pending switch, sent on a `0x00F7` report: the write, then (when it succeeded) the new
/// mode is published and forgotten. A failed write keeps it for the next report.
pub(super) fn switch(meta: &Meta) -> Vec<Action> {
    let Some(mode) = meta
        .store
        .get(meta.device.ieee_addr, STORE, |s: &Option<Json>| s.clone())
        .flatten()
    else {
        return vec![];
    };
    let lookup = table(&[("action_mode", 0), ("scene_mode", 1)]);
    let Ok(value) = get_from_lookup(&mode, &lookup).cloned() else {
        return vec![];
    };
    let write = ZclAction::write(
        "manuSpecificLumi",
        vec![("328".into(), Some(dt::UINT8), value)],
    )
    .manufacturer(MANUFACTURER_CODE)
    .disable_default_response(true);
    let ieee = meta.device.ieee_addr;
    let done = Action::for_device(move |_, store, _| {
        store.with(ieee, STORE, |s: &mut Option<Json>| *s = None);
        tracing::info!("operation_mode switch success!");
        let mut p = Payload::new();
        p.set("operation_mode", mode.clone());
        vec![Action::PublishState(p)]
    });
    vec![Action::Try {
        actions: vec![Action::Zcl(write), done],
        fallback: vec![],
    }]
}
