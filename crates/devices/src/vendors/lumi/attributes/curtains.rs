//! Curtain keys of `numericAttributes2Payload`: 107 of ZNCLBL01LM and 1032 - 1065 of ZNJLBL01LM
//! (Roller shade E1) / ZNCLBL01LM (Curtain driver E1).

use anyhow::Result;
use serde_json::{Map, Value as Json, json};

use super::{Cx, names, one};
use crate::extends::invert_cover;
use crate::utils::{assert_number, get_from_lookup};
use crate::vendors::lumi::curtain::terminal;
use crate::{Payload, PayloadExt, number_json};
use protocol::types::OpenClose;

/// 107 of ZNCLBL01LM: the position, left out while the motor stops or stands still
/// (Koenkk/zigbee-herdsman-converters#11911). 1057 of the same data object is the motor state.
pub(super) fn key_107(cx: &Cx, data: &Map<String, Json>, v: &Json, p: &mut Payload) -> Result<()> {
    let state = data.get("1057").and_then(Json::as_f64);
    let stored = terminal::running(cx.meta, cx.msg.endpoint);
    let running = state.is_some_and(|s| s < 2.0);
    if state == Some(2.0) || (stored == Some(false) && !running) {
        return Ok(());
    }
    let value = assert_number(v, None)?;
    let invert = invert_cover(cx.meta);
    let position = if invert { 100.0 - value } else { value };
    p.set("position", number_json(position));
    p.set("state", OpenClose::closed((position > 0.0) == invert));
    Ok(())
}

pub(super) fn curtain_keys(cx: &Cx, k: u32, v: &Json, p: &mut Payload) -> Result<()> {
    let invert = invert_cover(cx.meta);
    let endpoint = cx.msg.endpoint;
    match k {
        1032 if cx.is(&["ZNJLBL01LM"]) => {
            let speed = names(&[(0, "low"), (1, "medium"), (2, "high")]);
            p.set("motor_speed", get_from_lookup(v, &speed)?.clone());
        }
        1033 if cx.is(&["ZNJLBL01LM"]) => p.set("charging_status", json!(one(v))),
        1034 if cx.is(&["ZNJLBL01LM"]) => p.set("battery", v.clone()),
        1035 if cx.is(&["ZNCLBL01LM"]) => p.set("voltage", v.clone()),
        1055 if cx.is(&["ZNCLBL01LM"]) => {
            let value = assert_number(v, None)?;
            let target = if invert { 100.0 - value } else { value };
            terminal::remember_target(cx.meta, endpoint, target, false);
            let target = terminal::normalize(cx.meta, endpoint, target);
            p.set("target_position", number_json(target));
        }
        // 1056 is the target state (0 open, 1 close, 2 stop): not used, 0 and 1 aren't always
        // reported (Koenkk/zigbee-herdsman-converters#4307)
        1057 if cx.is(&["ZNCLBL01LM"]) => {
            let table = if invert {
                names(&[(0, "opening"), (1, "closing"), (2, "stopped")])
            } else {
                names(&[(0, "closing"), (1, "opening"), (2, "stopped")])
            };
            p.set("motor_state", get_from_lookup(v, &table)?.clone());
            let running = assert_number(v, None)? < 2.0;
            p.set("running", json!(running));
            terminal::set_running(cx.meta, endpoint, running);
        }
        1061 if cx.is(&["ZNCLBL01LM"]) => {
            let (open, close) = if invert { (2, 1) } else { (1, 2) };
            let table = names(&[(open, "manual_open"), (close, "manual_close")]);
            p.set("action", get_from_lookup(v, &table)?.clone());
        }
        1063 if cx.is(&["ZNCLBL01LM"]) => {
            // only checked, the lock state comes with 1064
            get_from_lookup(v, &names(&[(0, "UNLOCK"), (1, "LOCK")]))?;
        }
        1064 if cx.is(&["ZNCLBL01LM"]) => {
            let state = names(&[
                (0, "unlocked"),
                (1, "locked"),
                (2, "locking"),
                (3, "unlocking"),
            ]);
            p.set("hooks_state", get_from_lookup(v, &state)?.clone());
            let lock = names(&[(0, "UNLOCK"), (1, "LOCK"), (2, "UNLOCK"), (3, "LOCK")]);
            p.set("hooks_lock", get_from_lookup(v, &lock)?.clone());
        }
        1065 if cx.is(&["ZNCLBL01LM"]) => {
            p.set("illuminance", number_json(assert_number(v, None)? * 50.0));
        }
        _ => {}
    }
    Ok(())
}
