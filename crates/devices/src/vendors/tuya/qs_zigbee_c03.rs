//! Lonsonho QS-Zigbee-C03 (a TS130F curtain module), herdsman-converters' lonsonho.ts
//! `qsZigbeeC03Fz` / `qsZigbeeC03Tz`: `_TZ3210_ol1uhvza` moves to a commanded position from
//! where it thinks it is, which drifts. Before a move to an intermediate position the start
//! position is written to the device; once it has moved and reports STOP, the target is
//! written as its position a second later.

use std::collections::HashMap;
use std::sync::Arc;

use super::cover::{COVER, write};
use crate::extends::{
    CoverMeta, cover_position_set, cover_state_set, fz_cover_position_tilt, invert_cover,
    tz_cover_position_tilt, tz_cover_state,
};
use crate::{
    Action, ConvertTarget, Extend, Fields, Meta, REPORT, RespondImpl, Responder, number_json,
};
use protocol::types::Ieee;

/// herdsman's `globalStore` key
const KEY: &str = "qs_zigbee_c03_position";
const DRIFTING: &str = "_TZ3210_ol1uhvza";

/// A move to an intermediate position, per endpoint.
struct Pending {
    /// the raw position to write when the move ends
    target: f64,
    moved: bool,
    timer: bool,
}

type Moves = HashMap<u8, Pending>;

fn timer_key(endpoint: u8) -> String {
    format!("{KEY}_{endpoint}")
}

/// `qsZigbeeC03ClearPosition`: forgets the move of `endpoint` and stops its timer.
fn clear(meta: &Meta, endpoint: u8) -> Action {
    meta.store
        .with(meta.device.ieee_addr, KEY, |m: &mut Moves| {
            m.remove(&endpoint)
        });
    Action::CancelTimers {
        key: timer_key(endpoint),
    }
}

/// The timer fired: forget the move and tell the device it is at the target (a failure is only
/// logged by herdsman).
fn correct(ieee: Ieee, endpoint: u8, target: f64) -> Action {
    Action::for_device(move |_, store, _| {
        store.with(ieee, KEY, |m: &mut Moves| m.remove(&endpoint));
        let position = write(
            "currentPositionLiftPercentage",
            number_json(target),
            Some(endpoint),
        );
        vec![Action::Optional(Box::new(position))]
    })
}

/// `qsZigbeeC03Fz.cover_position_tilt`: a move is over when the motor reported moving (0 or 2)
/// and then STOP (1); the correction is sent a second later.
fn responder() -> Responder {
    Responder {
        cluster: COVER.into(),
        types: REPORT.to_vec(),
        respond: RespondImpl::Native(Arc::new(|msg, meta| {
            let Some(moving) = msg.data.get_u64("tuyaMovingState") else {
                return vec![];
            };
            let ep = msg.endpoint;
            let fire = meta
                .store
                .with(meta.device.ieee_addr, KEY, |m: &mut Moves| {
                    let pending = m.get_mut(&ep)?;
                    if moving == 0 || moving == 2 {
                        pending.moved = true;
                    } else if pending.moved && moving == 1 && !pending.timer {
                        pending.timer = true;
                        return Some(pending.target);
                    }
                    None
                });
            fire.map(|target| {
                vec![Action::Timer {
                    key: timer_key(ep),
                    ms: 1000,
                    action: Box::new(correct(meta.device.ieee_addr, ep, target)),
                }]
            })
            .unwrap_or_default()
        })),
    }
}

/// `fz.cover_position_tilt`, `tz.cover_state` and `tz.cover_position_tilt` with the position
/// correction of `_TZ3210_ol1uhvza`.
pub fn qs_zigbee_c03_cover(cm: CoverMeta) -> Extend {
    let state = tz_cover_state().on_set(|key, value, set| {
        let mut r = cover_state_set(key, value)?;
        r.actions.insert(0, clear(&set.meta, set.endpoint_id()));
        Ok(r)
    });
    let position = tz_cover_position_tilt(cm).on_set(move |key, value, set| {
        let ep = set.endpoint_id();
        let mut actions = vec![clear(&set.meta, ep)];
        let start = set.meta.state.get_f64("position");
        if set.meta.device.manuf_name.as_deref() == Some(DRIFTING)
            && key == "position"
            && matches!(set.target, ConvertTarget::Endpoint(_))
            && let (Some(v), Some(start)) = (value.as_f64(), start)
            && v > 0.0
            && v < 100.0
        {
            // Repeating the current target can result in a nearly full travel move.
            if v == start {
                return Ok(crate::SetResult {
                    actions,
                    state: crate::Payload::from_iter([("position".to_string(), value.clone())]),
                });
            }
            // `!(coverInverted ? !invert_cover : invert_cover)`
            let invert = cm.inverted == invert_cover(&set.meta);
            let raw = |p: f64| if invert { 100.0 - p } else { p };
            actions.push(write(
                "currentPositionLiftPercentage",
                number_json(raw(start)),
                Some(ep),
            ));
            let pending = Pending {
                target: raw(v),
                moved: false,
                timer: false,
            };
            set.meta
                .store
                .with(set.meta.device.ieee_addr, KEY, |m: &mut Moves| {
                    m.insert(ep, pending);
                });
        }
        let mut r = cover_position_set(cm, key, value, &set.meta)?;
        actions.append(&mut r.actions);
        r.actions = actions;
        Ok(r)
    });
    Extend {
        from_zigbee: vec![fz_cover_position_tilt(cm)],
        to_zigbee: vec![state, position],
        responders: vec![responder()],
        ..Default::default()
    }
}
