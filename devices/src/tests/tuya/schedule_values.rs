//! Tuya schedule value converters of single devices (lib/tuya.ts `valueConverter`):
//! `thermostatScheduleDaySingleDP` (TV02), `thermostatScheduleDayMultiDP_TRV602Z_WithDayNumber`,
//! `thermostatScheduleDayMultiDP_TRV603WZ`, `thermostatHolidayStartStopUnixTS` and
//! `thermostatSchedule`. Expected values worked out from herdsman's code.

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
