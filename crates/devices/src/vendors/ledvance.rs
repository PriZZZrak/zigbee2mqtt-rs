//! `ledvanceLight()` (lib/ledvance.ts, also OSRAM and Sylvania): `m.light` with the OSRAM
//! cluster and `ledvance_commands` (`set_transition`, `remember_state`).

use anyhow::Result;
use serde_json::{Value as Json, json};

use crate::exposes::{access, presets};
use crate::light::{LightArgs, light};
use crate::utils::{assert_number, assert_string};
use crate::{Action, CustomCluster, Extend, Payload, SetResult, ToZigbee, ZclAction, number_json};
use protocol::zcl::{dt, status_name};

/// `Zcl.ManufacturerCode.OSRAM_SYLVANIA`
const OSRAM: u16 = 0x110c;

/// `Number(x.toFixed(1))`
fn fixed1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn ledvance_set(key: &str, value: &Json) -> Result<Vec<Action>> {
    Ok(match key {
        "osram_set_transition" | "set_transition" => {
            if !protocol::js::truthy(value) {
                return Ok(vec![]);
            }
            let v = assert_number(value, Some(key))?;
            // half seconds, in tenths; 1 (0.1 s) below a second
            let t = if v > 1.0 {
                fixed1((fixed1(v * 2.0)).round() / 2.0) * 10.0
            } else {
                1.0
            };
            vec![Action::Zcl(ZclAction::write(
                "genLevelCtrl",
                vec![
                    ("18".into(), Some(dt::UINT16), number_json(t)),
                    ("19".into(), Some(dt::UINT16), number_json(t)),
                ],
            ))]
        }
        // osram_remember_state / remember_state: save / reset the startup parameters
        _ => match value {
            Json::Bool(true) => vec![osram_command(0x01)],
            Json::Bool(false) => vec![osram_command(0x02)],
            _ => vec![],
        },
    })
}

/// `ledvanceExtend.addmanuSpecificOsramCluster()`
fn osram_cluster() -> CustomCluster {
    CustomCluster::from_herdsman(json!({
        "name": "manuSpecificOsram",
        "ID": 0xfc0f,
        "attributes": {},
        "commands": {
            "saveStartupParams": {"name": "saveStartupParams", "ID": 0x01, "parameters": []},
            "resetStartupParams": {"name": "resetStartupParams", "ID": 0x02, "parameters": []},
            "setPowerOnState": {"name": "setPowerOnState", "ID": 0x0c,
                                "parameters": [{"name": "mode", "type": dt::UINT8}]},
        },
        "commandsResponse": {
            "saveStartupParamsRsp": {"name": "saveStartupParamsRsp", "ID": 0x00, "parameters": []},
        },
    }))
}

/// A command of the OSRAM cluster (`saveStartupParams` 0x01, `resetStartupParams` 0x02).
fn osram_command(id: u8) -> Action {
    Action::Zcl(ZclAction::command("manuSpecificOsram", id, vec![]).manufacturer(Some(OSRAM)))
}

/// `ledvanceTz.ledvance_commands` (publishes no state)
pub fn tz_ledvance_commands() -> ToZigbee {
    ToZigbee::new(
        [
            "set_transition",
            "remember_state",
            "osram_set_transition",
            "osram_remember_state",
        ]
        .map(String::from)
        .to_vec(),
    )
    .on_set(|key, value, _| {
        Ok(SetResult {
            actions: ledvance_set(key, value)?,
            state: Payload::new(),
        })
    })
}

/// `ledvanceLight(args)`: `args` as passed to `m.light` (with the LEDVANCE defaults applied).
pub fn ledvance_light(args: &LightArgs) -> Extend {
    let mut ext = light(args);
    ext.custom_clusters.push(osram_cluster());
    ext.to_zigbee.push(tz_ledvance_commands());
    ext
}

/// `ledvancePowerOnBehavior()`: `power_on_behavior` (`off` / `on`) set with the OSRAM cluster's
/// `setPowerOnState` (mode 0x01 / 0x03); a failure status of its default response is
/// `Failed to set 'power_on_behavior' (<status>)`.
pub fn ledvance_power_on_behavior() -> Extend {
    let tz = ToZigbee::new(vec!["power_on_behavior".to_string()]).on_set(|key, value, _| {
        let value = assert_string(value, Some(key))?.to_lowercase();
        let mode = match value.as_str() {
            "off" => 0x01,
            "on" => 0x03,
            _ => anyhow::bail!("'{key}' must be 'off' or 'on', got '{value}'"),
        };
        let command =
            ZclAction::command("manuSpecificOsram", 0x0c, vec![mode]).manufacturer(Some(OSRAM));
        let on_status = (1..=u8::MAX)
            .map(|code| {
                let message = format!("Failed to set '{key}' ({})", status_name(code));
                (code, vec![Action::Fail(message)])
            })
            .collect();
        Ok(SetResult {
            actions: vec![Action::OnStatus {
                actions: vec![Action::Zcl(command)],
                on_status,
            }],
            state: Payload::from_iter([("power_on_behavior".to_string(), Json::from(value))]),
        })
    });
    Extend {
        to_zigbee: vec![tz],
        exposes: vec![presets::power_on_behavior(&["off", "on"]).with_access(access::STATE_SET)],
        ..Default::default()
    }
}
