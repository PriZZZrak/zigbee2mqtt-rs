//! Namron (herdsman-converters `lib/namron.ts`): the thermostats Namron shares with Sunricher,
//! and the child lock other brands' thermostats use too.

use std::sync::Arc;

use serde_json::{Value as Json, json};

use crate::converters::{fz, read, write};
use crate::number::number_json;
use crate::utils::{assert_number, get_from_lookup};
use crate::vendors::sunricher::MANUFACTURER_CODE;
use crate::{Action, FromZigbee, Payload, PayloadExt, REPORT, SetResult, ToZigbee, ZclAction};
use protocol::js;
use protocol::types::OnOff;
use protocol::zcl::dt;

const THERMOSTAT: &str = "hvacThermostat";
const USER_INTERFACE: &str = "hvacUserInterfaceCfg";

/// `namron.fromZigbee.namron_hvac_user_interface`: the keypad lockout as `child_lock`.
pub fn fz_hvac_user_interface() -> FromZigbee {
    fz(
        USER_INTERFACE,
        REPORT,
        vec![],
        Arc::new(|msg, _| {
            let mut result = Payload::new();
            if let Some(lockout) = msg.data.get("keypadLockout") {
                let unlocked = lockout.as_f64() == Some(0.0);
                result.set("child_lock", if unlocked { "UNLOCK" } else { "LOCK" });
            }
            Some(result)
        }),
    )
}

/// `namron.toZigbee.namron_thermostat_child_lock`: anything but `"LOCK"` unlocks.
pub fn tz_thermostat_child_lock() -> ToZigbee {
    ToZigbee::new(["child_lock"])
        .on_set(|key, value, _| {
            let lockout = u8::from(value == "LOCK");
            Ok(SetResult {
                actions: vec![write(USER_INTERFACE, "keypadLockout", json!(lockout))],
                state: Payload::from_iter([(key.to_string(), value.clone())]),
            })
        })
        .get_actions(vec![read(USER_INTERFACE, &["keypadLockout"])])
}

/// How a [`Setting`]'s attribute maps to its value.
enum Codec {
    /// Names of an enum8; an unknown value isn't published, an unknown name is refused.
    Names(&'static [(&'static str, u8)]),
    /// The attribute divided by `scale`, written with the data type; `round` writes an integer.
    Scaled { scale: f64, round: bool, ty: u8 },
    /// The uint8 as it is, in both directions.
    Plain,
    /// `ON` for anything but 0; only `"ON"` turns it on.
    OnOff,
}

/// A manufacturer specific hvacThermostat attribute and the key it is published as.
struct Setting {
    key: &'static str,
    attribute: &'static str,
    id: u16,
    codec: Codec,
}

const fn setting(key: &'static str, attribute: &'static str, id: u16, codec: Codec) -> Setting {
    Setting {
        key,
        attribute,
        id,
        codec,
    }
}

const SETTINGS: &[Setting] = &[
    setting(
        "lcd_brightness",
        "lcdBrightness",
        0x1000,
        Codec::Names(&[("low", 0), ("mid", 1), ("high", 2)]),
    ),
    setting(
        "button_vibration_level",
        "buttonVibrationLevel",
        0x1001,
        Codec::Names(&[("off", 0), ("low", 1), ("high", 2)]),
    ),
    setting(
        "floor_sensor_type",
        "floorSensorType",
        0x1002,
        Codec::Names(&[("10k", 1), ("15k", 2), ("50k", 3), ("100k", 4), ("12k", 5)]),
    ),
    setting(
        "sensor",
        "controlType",
        0x1003,
        Codec::Names(&[("air", 0), ("floor", 1), ("both", 2)]),
    ),
    setting(
        "powerup_status",
        "powerUpStatus",
        0x1004,
        Codec::Names(&[("default", 0), ("last_status", 1)]),
    ),
    setting(
        "floor_sensor_calibration",
        "floorSensorCalibration",
        0x1005,
        Codec::Scaled {
            scale: 10.0,
            round: true,
            ty: dt::INT8,
        },
    ),
    setting("dry_time", "dryTime", 0x1006, Codec::Plain),
    setting(
        "mode_after_dry",
        "modeAfterDry",
        0x1007,
        Codec::Names(&[("off", 0), ("manual", 1), ("auto", 2), ("away", 3)]),
    ),
    setting(
        "temperature_display",
        "temperatureDisplay",
        0x1008,
        Codec::Names(&[("room", 0), ("floor", 1)]),
    ),
    setting(
        "window_open_check",
        "windowOpenCheck2",
        0x1009,
        Codec::Scaled {
            scale: 2.0,
            round: false,
            ty: dt::UINT8,
        },
    ),
    setting(
        "hysterersis",
        "hysterersis",
        0x100a,
        Codec::Scaled {
            scale: 10.0,
            round: false,
            ty: dt::UINT8,
        },
    ),
    setting(
        "display_auto_off_enabled",
        "displayAutoOffEnable",
        0x100b,
        Codec::Names(&[("disabled", 0), ("enabled", 1)]),
    ),
    setting(
        "alarm_airtemp_overvalue",
        "alarmAirTempOverValue",
        0x2001,
        Codec::Plain,
    ),
    setting("away_mode", "awayModeSet", 0x2002, Codec::OnOff),
];

impl Setting {
    /// The published value of the attribute's `raw`.
    fn decode(&self, raw: &Json) -> Option<Json> {
        match &self.codec {
            // any value but 0 is `enabled`
            Codec::Names(names) if self.key == "display_auto_off_enabled" => {
                Some(json!(names[usize::from(js::truthy(raw))].0))
            }
            Codec::Names(names) => names
                .iter()
                .find(|(_, v)| raw.as_u64() == Some(u64::from(*v)))
                .map(|(name, _)| json!(name)),
            Codec::Scaled { scale, .. } => Some(number_json(js::number(raw) / scale)),
            Codec::Plain => Some(raw.clone()),
            Codec::OnOff => Some(OnOff::from(js::truthy(raw)).into()),
        }
    }

    /// The write of a `/set` value.
    fn encode(&self, value: &Json) -> anyhow::Result<Action> {
        let (ty, raw) = match &self.codec {
            Codec::Names(names) => (dt::ENUM8, json!(get_from_lookup(value, names)?)),
            Codec::Scaled { scale, round, ty } => {
                let scaled = assert_number(value, None)? * scale;
                let raw = if *round {
                    js::math_round(scaled)
                } else {
                    scaled
                };
                (*ty, number_json(raw))
            }
            Codec::Plain => (dt::UINT8, value.clone()),
            Codec::OnOff => (dt::ENUM8, json!(u8::from(value == "ON"))),
        };
        Ok(Action::Zcl(
            ZclAction::write(THERMOSTAT, vec![(self.id.to_string(), Some(ty), raw)])
                .manufacturer(MANUFACTURER_CODE),
        ))
    }
}

fn find(key: &str) -> anyhow::Result<&'static Setting> {
    (SETTINGS.iter().find(|s| s.key == key))
        .ok_or_else(|| anyhow::anyhow!("Unhandled key toZigbee.namron_thermostat.convertGet {key}"))
}

/// `namron.fromZigbee.namron_thermostat`
pub fn fz_thermostat() -> FromZigbee {
    fz(
        THERMOSTAT,
        REPORT,
        vec![],
        Arc::new(|msg, _| {
            let mut result = Payload::new();
            for setting in SETTINGS {
                let raw = msg.data.get(setting.attribute);
                if let Some(value) = raw.and_then(|raw| setting.decode(raw)) {
                    result.set(setting.key, value);
                }
            }
            Some(result)
        }),
    )
}

/// `namron.toZigbee.namron_thermostat`: publishes nothing itself, the device reports the change.
pub fn tz_thermostat() -> ToZigbee {
    ToZigbee::new(SETTINGS.iter().map(|s| s.key))
        .on_set(|key, value, _| Ok(find(key)?.encode(value)?.into()))
        .on_get(|key, _| {
            let read = ZclAction::read(THERMOSTAT, [find(key)?.attribute]);
            Ok(vec![Action::Zcl(read.manufacturer(MANUFACTURER_CODE))])
        })
}
