//! Tuya schedule value converters of single devices (lib/tuya.ts `valueConverter`):
//! `thermostatScheduleDaySingleDP` (TV02), `thermostatScheduleDayMultiDP_TRV602Z_WithDayNumber`,
//! `thermostatScheduleDayMultiDP_TRV603WZ`, `thermostatHolidayStartStopUnixTS` and
//! `thermostatSchedule`. Expected values worked out from herdsman's code (the thermosphere
//! schedules: herdsman-converters 26.139.0 run in node).

use serde_json::{Value as Json, json};

use super::*;

/// `thermostatScheduleDaySingleDP`: periods of 10 minutes, up to 24:00; sent for the days
/// `working_day` groups, padded to 10 periods.
#[test]
fn tv02_schedule_day() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE200_sur6q7ko");
    let day = [24, 0, 200, 51, 0, 215, 144, 0, 180, 1, 0, 1];
    assert_eq!(
        convert(&reg, &def, &dev, report(json!([raw_dp(108, &day)]))),
        json!({"schedule_monday": "04:00/20 08:30/21.5 24:00/18"})
    );

    let def = (&*def, &dev);
    let schedule = |week_day, text| json!({"week_day": week_day, "schedule": text});
    let mut expected = vec![106, 0, 0, 31, 31, 24, 0, 200, 51, 0, 215, 144, 0, 180];
    expected.extend([144, 0, 180].repeat(7));
    let monday = schedule("monday", "04:00/20 08:30/21.5 24:00/18");
    let workdays = json!({"working_day": "mon_fri+sat+sun"});
    let r = set_with_state(&reg, def, "schedule", monday.clone(), workdays.clone()).unwrap();
    assert_eq!(request(&r).1, expected);
    // Saturday on its own, without `working_day` each day on its own
    let saturday = schedule("saturday", "04:00/20 24:00/18");
    let r = set_with_state(&reg, def, "schedule", saturday, workdays).unwrap();
    assert_eq!(request(&r).1[4], 32);
    let r = set(&reg, def, "schedule", monday.clone()).unwrap();
    assert_eq!(request(&r).1[4], 1);

    let err = |value: Json, state: Json| {
        set_with_state(&reg, def, "schedule", value, state)
            .unwrap_err()
            .to_string()
    };
    assert_eq!(
        err(schedule("x", "04:00/20 24:00/18"), json!({})),
        "Invalid \"week_day\" property value: x"
    );
    assert_eq!(
        err(monday, json!({"working_day": "weekly"})),
        "Invalid \"working_day\" property, need to set it before"
    );
    assert_eq!(
        err(schedule("monday", "24:00/18"), json!({})),
        "There cannot be less than 2 periods in the schedule: [object Object]"
    );
    assert_eq!(
        err(schedule("monday", "04:05/20 24:00/18"), json!({})),
        "Invalid hour, minute or temperature of: 04:05/20"
    );
    assert_eq!(
        err(schedule("monday", "08:00/20 04:00/18"), json!({})),
        "The hour of the next segment can't be less than the previous one: 8 > 4"
    );
}

/// `thermostatScheduleDayMultiDP_TRV602Z_WithDayNumber(1)`: the day number, then 6
/// transitions of `[0xc0 + minutes high, minutes low, preset << 4, temperature * 10]`.
#[test]
fn trv602z_schedule_day() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE204_qyr2m29i");
    let day = [
        1, 0xc1, 0x68, 0x30, 210, 0xc1, 0xe0, 0x20, 170, 0xc2, 0xd0, 0x30, 210, 0xc3, 0x48, 0x20,
        170, 0xc4, 0x38, 0x30, 210, 0xc5, 0x28, 0x20, 170,
    ];
    let text = "06:00/21.0/3 08:00/17.0/2 12:00/21.0/3 14:00/17.0/2 18:00/21.0/3 22:00/17.0/2";
    assert_eq!(
        convert(&reg, &def, &dev, report(json!([raw_dp(102, &day)]))),
        json!({ "schedule_monday": text })
    );
    let def = (&*def, &dev);
    let r = set(&reg, def, "schedule_monday", json!(text)).unwrap();
    let mut expected = vec![102, 0, 0, 25];
    expected.extend(day);
    assert_eq!(request(&r).1, expected);
    let err = |v: &str| {
        set(&reg, def, "schedule_monday", json!(v))
            .unwrap_err()
            .to_string()
    };
    assert_eq!(
        err(&text.replace("06:00/21.0/3", "06:00/21.0/4")),
        "Invalid preset (2 = eco, 3 = comfort) of: 06:00/21.0/4"
    );
    assert_eq!(
        err("06:00/21.0/3 08:00/17.0/2"),
        "Invalid schedule: there should be 6 transitions"
    );
    assert_eq!(
        err(&text.replace("06:00/21.0/3", "06:00/21.0")),
        "Invalid schedule: wrong transition format: 06:00/21.0"
    );
}

/// `thermostatScheduleDayMultiDP_TRV603WZ` and `thermostatHolidayStartStopUnixTS`.
#[test]
fn trv603wz_schedule_and_holiday() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE284_ymldrmzx");
    let state = |dp| convert(&reg, &def, &dev, report(json!([dp])));
    // metadata 7, 4 bytes: 06:30 at 21, 17:00 at 17
    assert_eq!(
        state(raw_dp(103, &[7, 4, 63, 42, 170, 34])),
        json!({"schedule_monday": "06:30/21.0 17:00/17.0"})
    );
    let holiday = [103, 116, 133, 128, 103, 135, 170, 72];
    assert_eq!(
        state(raw_dp(110, &holiday)),
        json!({"holiday_time": "2025/01/01 00:00 | 2025/01/15 12:30"})
    );
    assert_eq!(state(raw_dp(110, &[1, 2])), json!({"holiday_time": ""}));

    let def = (&*def, &dev);
    let sent = |key, v: &str| request(&set(&reg, def, key, json!(v)).unwrap()).1;
    assert_eq!(
        sent("schedule_monday", "06:30/21.0  17:00/17"),
        [103, 0, 0, 6, 7, 4, 63, 42, 170, 34]
    );
    // a minute that isn't a multiple of 10 is truncated by the buffer
    assert_eq!(sent("schedule_tuesday", "06:35/21.5")[4..], [7, 2, 63, 43]);
    let err = |v: &str| {
        set(&reg, def, "schedule_monday", json!(v))
            .unwrap_err()
            .to_string()
    };
    assert_eq!(
        err("6:30/21"),
        "Invalid schedule segment \"6:30/21\", expected format \"HH:MM/TT.T\""
    );
    assert_eq!(
        err("24:00/21"),
        "Invalid hour \"24\" in schedule segment \"24:00/21\", must be 0-23"
    );
    assert_eq!(
        err("10:60/21"),
        "Invalid minute \"60\" in schedule segment \"10:60/21\", must be 0-59"
    );

    let mut expected = vec![110, 0, 0, 8];
    expected.extend(holiday);
    assert_eq!(
        sent("holiday_time", "2025/01/01 00:00 | 2025/01/15 12:30"),
        expected
    );
    // Date.UTC carries a 13th month into the next year
    assert_eq!(
        sent("holiday_time", "2025/13/01 00:00 | 2025/01/15 12:30")[4..8],
        sent("holiday_time", "2026/01/01 00:00 | 2025/01/15 12:30")[4..8]
    );
}

/// `thermostatSchedule`: 12 bytes per schedule with a checksum, as base64 text.
#[test]
fn thermostat_schedules_base64() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE284_roujjevx");
    let schedule = json!({
        "enabled": true,
        "work_mode": "cooling",
        "temperature_f": 72.5,
        "start": {"hour": 6, "minute": 30},
        "end": {"hour": 22, "minute": 0},
        "week_days": {
            "sunday": false, "monday": true, "tuesday": false, "wednesday": false,
            "thursday": false, "friday": true, "saturday": false,
        },
    });
    let text = "AIACgtUBhgUoIgKv";
    assert_eq!(
        convert(&reg, &def, &dev, report(json!([string_dp(7, text)]))),
        json!({ "schedules": [schedule] })
    );
    let r = set(&reg, (&def, &dev), "schedules", json!([schedule])).unwrap();
    let mut expected = vec![7, 3, 0, 16];
    expected.extend(text.as_bytes());
    assert_eq!(request(&r).1, expected);
}

/// TS0601_thermostat_thermosphere (herdsman-converters 26.139.0 `thermosphereScheduleDatapoints`):
/// datapoint 16 changes the transitions it names of every day in its mask; a day's schedule is
/// sent as one transition per message.
#[test]
fn thermosphere_schedules() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE200_ha0vwoew");
    let monday = "08:00/20.0 09:00/16.0 16:00/25.0 23:30/16.0";
    let report = report(json!([raw_dp(
        16,
        &[3, 0, 6, 0, 0, 190, 2, 16, 30, 0, 250]
    )]));
    let state = json!({ "schedule_monday": monday });
    assert_eq!(
        convert_in(&reg, &def, &dev, state, report),
        json!({
            "schedule_monday": "06:00/19.0 09:00/16.0 16:30/25.0 23:30/16.0",
            "schedule_tuesday": "06:00/19.0 00:00/16.0 16:30/25.0 00:00/16.0",
        })
    );

    let schedule = "06:00/19.0 09:00/16.0 16:00/25.0 23:30/16.0";
    let r = set(&reg, (&def, &dev), "schedule_wednesday", json!(schedule)).unwrap();
    assert_eq!(
        frames(&r.actions),
        [
            vec![16, 0, 0, 6, 4, 0, 6, 0, 0, 190],
            vec![16, 0, 0, 6, 4, 1, 9, 0, 0, 160],
            vec![16, 0, 0, 6, 4, 2, 16, 0, 0, 250],
            vec![16, 0, 0, 6, 4, 3, 23, 30, 0, 160],
        ]
    );
    assert_eq!(
        Json::Object(r.state),
        json!({ "schedule_wednesday": schedule })
    );
}

/// `hhst001Schedule(day)` (HHST001): the schedule's unit is datapoint 46 of the same message
/// (1 = fahrenheit, whole degrees in 32..104), else the state's `temperature_scale`
/// (celsius, tenths in 5..45); a schedule can't be set before the unit is known.
#[test]
fn hhst001_schedules() {
    let reg = registry();
    let (def, dev) = tuya(&reg, "TS0601", "_TZE284_6l44ypoc");
    let bytes = [1, 6, 0, 0, 68, 12, 0, 0, 72, 18, 0, 0, 200, 22, 0, 1, 194];
    let celsius = json!({ "temperature_scale": "celsius" });
    let report_in = |dps: Json, state: Json| convert_in(&reg, &def, &dev, state, report(dps));
    assert_eq!(
        report_in(json!([raw_dp(112, &bytes)]), celsius.clone()),
        json!({ "schedule_monday": "06:00/6.8 12:00/7.2 18:00/20.0 22:00/45.0" })
    );
    assert_eq!(
        report_in(
            json!([enum_dp(46, 1), raw_dp(112, &bytes)]),
            celsius.clone()
        ),
        json!({
            "temperature_scale": "fahrenheit",
            "schedule_monday": "06:00/68.0 12:00/72.0 18:00/200.0 22:00/450.0",
        })
    );

    // `hhst001DeadzoneScale` 10 for this manufacturer; the limits come in degrees or tenths
    assert_eq!(
        report_in(
            json!([value_dp(104, 15), value_dp(19, 400), value_dp(26, 12)]),
            json!({})
        ),
        json!({ "deadzone_temperature": 1.5, "max_temperature": 40, "min_temperature": 12 })
    );

    let def = (&*def, &dev);
    let r = set(&reg, def, "deadzone_temperature", json!(1.5)).unwrap();
    assert_eq!(request(&r).1, [104, 2, 0, 4, 0, 0, 0, 15]);
    let monday = |text: &str, state: Json| {
        set_with_state(&reg, def, "schedule_monday", json!(text), state).map(|r| request(&r).1)
    };
    assert_eq!(
        monday(
            "06:00/68 12:00/72 18:00/70 22:00/104",
            json!({ "temperature_scale": "fahrenheit" })
        )
        .unwrap(),
        [
            112, 0, 0, 17, 1, 6, 0, 0, 68, 12, 0, 0, 72, 18, 0, 0, 70, 22, 0, 0, 104
        ]
    );
    assert_eq!(
        monday("06:00/20 12:00/21.5 18:00/5 22:00/45", celsius.clone()).unwrap(),
        [
            112, 0, 0, 17, 1, 6, 0, 0, 200, 12, 0, 0, 215, 18, 0, 0, 50, 22, 0, 1, 194
        ]
    );
    let err = |text: &str, state: Json| monday(text, state).unwrap_err().to_string();
    assert!(
        err("06:00/46 12:00/21.5 18:00/5 22:00/45", celsius)
            .contains("Invalid hour, minute or temperature of: 06:00/46")
    );
    assert!(
        err("06:00/20 12:00/21.5 18:00/5 22:00/45", json!({})).contains(
            "Select a temperature unit and wait for its report before editing a schedule"
        )
    );
}
