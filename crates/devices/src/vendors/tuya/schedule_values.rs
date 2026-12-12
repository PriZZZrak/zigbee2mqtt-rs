//! herdsman's Tuya schedule value converters (lib/tuya.ts) of single devices:
//! `thermostatScheduleDaySingleDP` (TV02), `thermostatScheduleDayMultiDP_TRV602Z(_WithDayNumber)`,
//! `thermostatScheduleDayMultiDP_TRV603WZ` and `thermostatSchedule` (base64 schedules).

use anyhow::{Result, bail};
use serde_json::{Value as Json, json};

use crate::number::number_json;
use crate::utils::assert_string;
use crate::{Payload, PayloadExt};
use protocol::js;
use protocol::js::buffer::{Endian, IntFormat, base64, read_int, write_int};

/// `String(n).padStart(2, "0")`
fn two(n: f64) -> String {
    format!("{:0>2}", js::number_to_string(n))
}

/// `Buffer.from([value])`: a number modulo 256 (NaN is 0).
fn byte(value: f64) -> u8 {
    js::to_uint32(value).to_le_bytes()[0]
}

/// `thermostatScheduleDaySingleDP.from`: 10 periods of `[time / 10 min, temperature * 10
/// (u16 BE)]`, up to the one ending at 24:00.
pub(super) fn single_dp_from(v: &[u8]) -> String {
    let at = |i: usize| v.get(i).map_or(f64::NAN, |b| f64::from(*b));
    let mut schedule = Vec::new();
    for i in 0..10 {
        let hours = at(i * 3) * 10.0 / 60.0;
        let r_hours = hours.floor();
        let r_minutes = js::math_round((hours - r_hours) * 60.0);
        // `Buffer.from([undefined, undefined])` is [0, 0]
        let temp_bytes = |j: usize| v.get(j).copied().unwrap_or_default();
        let temp = f64::from(u16::from_be_bytes([
            temp_bytes(i * 3 + 1),
            temp_bytes(i * 3 + 2),
        ]));
        schedule.push(format!(
            "{}:{}/{}",
            two(r_hours),
            two(r_minutes),
            js::number_to_string(temp / 10.0)
        ));
        if r_hours == 24.0 {
            break;
        }
    }
    schedule.join(" ")
}

/// The day bits of `thermostatScheduleDaySingleDP`.
const DAY_BYTES: [(&str, u8); 7] = [
    ("monday", 1),
    ("tuesday", 2),
    ("wednesday", 4),
    ("thursday", 8),
    ("friday", 16),
    ("saturday", 32),
    ("sunday", 64),
];

/// `thermostatScheduleDaySingleDP.to`: `{week_day, schedule: "HH:MM/T .."}` for the days the
/// state's `working_day` groups it with, 2 to 10 periods padded to 10.
pub(super) fn single_dp_to(v: &Json, state: &Payload) -> Result<Vec<u8>> {
    let week_day = assert_string(v.get("week_day").unwrap_or(&Json::Null), Some("week_day"))?;
    let Some(&(_, day)) = DAY_BYTES.iter().find(|(d, _)| *d == week_day) else {
        bail!("Invalid \"week_day\" property value: {week_day}");
    };
    let schedule_type = match state.get("working_day").filter(|w| js::truthy(w)) {
        Some(w) => js::string(w),
        None => "separate".to_string(),
    };
    let first = match schedule_type.as_str() {
        "mon_sun" => 127,
        "mon_fri+sat+sun" if !["saturday", "sunday"].contains(&week_day) => 31,
        "mon_fri+sat+sun" | "separate" => day,
        _ => bail!("Invalid \"working_day\" property, need to set it before"),
    };
    let text = assert_string(v.get("schedule").unwrap_or(&Json::Null), Some("schedule"))?;
    let periods: Vec<&str> = text.split(' ').collect();
    if periods.len() > 10 {
        bail!("There cannot be more than 10 periods in the schedule: [object Object]");
    }
    if periods.len() < 2 {
        bail!("There cannot be less than 2 periods in the schedule: [object Object]");
    }
    let mut payload = vec![first];
    let mut prev_hour: Option<f64> = None;
    for period in &periods {
        let mut time_temp = period.split('/');
        let mut hm = time_temp.next().unwrap_or_default().split(':');
        let int = |s: Option<&str>| s.map_or(f64::NAN, |s| js::parse_int(&json!(s)));
        let (h, m) = (int(hm.next()), int(hm.next()));
        let temp = time_temp
            .next()
            .map_or(f64::NAN, |t| js::parse_float(&json!(t)));
        // NaN passes the comparisons but not the `!== 0` remainders
        #[expect(
            clippy::manual_range_contains,
            reason = "NaN passes the comparisons, as in herdsman"
        )]
        if h < 0.0
            || h > 24.0
            || m < 0.0
            || m >= 60.0
            || m % 10.0 != 0.0
            || temp < 5.0
            || temp > 30.0
            || temp % 0.5 != 0.0
        {
            bail!("Invalid hour, minute or temperature of: {period}");
        }
        if let Some(prev) = prev_hour.filter(|p| *p > h) {
            bail!(
                "The hour of the next segment can't be less than the previous one: {} > {}",
                js::number_to_string(prev),
                js::number_to_string(h)
            );
        }
        prev_hour = Some(h);
        let tenths = js::to_uint32(temp * 10.0);
        let [_, _, hi, lo] = tenths.to_be_bytes();
        payload.extend([byte((h * 60.0 + m) / 10.0), hi, lo]);
    }
    for _ in periods.len()..10 {
        // 24:00 at 18 degrees
        payload.extend([144, 0, 180]);
    }
    Ok(payload)
}

/// `Number.parseInt(v[i], 10)` of a byte (NaN past the end).
fn int_at(v: &[u8], i: usize) -> f64 {
    v.get(i).map_or(f64::NAN, |b| f64::from(*b))
}

/// `thermostatScheduleDayMultiDP_TRV602Z.from`: 6 transitions of `[0xc0 + time high, time low,
/// preset << 4, temperature * 10]` after the day number.
pub(super) fn trv602z_from(v: &[u8]) -> String {
    let mut schedule = Vec::new();
    for index in (1..24).step_by(4) {
        let first = js::to_int32(int_at(v, index) - 192.0) << 8;
        let minutes = f64::from(first | js::to_int32(int_at(v, index + 1)));
        let preset = js::to_int32(int_at(v, index + 2)) >> 4;
        schedule.push(format!(
            "{}:{}/{}/{preset}",
            two((minutes / 60.0).floor()),
            two(minutes % 60.0),
            js::to_fixed(int_at(v, index + 3) / 10.0, 1)
        ));
    }
    schedule.join(" ")
}

/// `thermostatScheduleDayMultiDP_TRV602Z.to`: `"HH:MM/T.T/P" x 6` (P 2 = eco, 3 = comfort),
/// after `day` when given (`..._WithDayNumber(day)`).
pub(super) fn trv602z_to(v: &Json, day: Option<u8>) -> Result<Vec<u8>> {
    let Some(text) = v.as_str() else {
        bail!("v.split is not a function");
    };
    let transitions: Vec<&str> = text.split(' ').collect();
    if transitions.len() != 6 {
        bail!("Invalid schedule: there should be 6 transitions");
    }
    let mut payload: Vec<u8> = day.into_iter().collect();
    for transition in transitions {
        let parts: Vec<&str> = transition.split('/').collect();
        let [time, temperature, preset] = parts[..] else {
            bail!("Invalid schedule: wrong transition format: {transition}");
        };
        let int = |s: Option<&str>| s.map_or(f64::NAN, |s| js::parse_int(&json!(s)));
        let mut hm = time.split(':');
        let (hour, min) = (int(hm.next()), int(hm.next()));
        let temperature = (js::parse_float(&json!(temperature)) * 10.0).floor();
        let preset = int(Some(preset));
        #[expect(
            clippy::manual_range_contains,
            reason = "NaN passes the comparisons, as in herdsman"
        )]
        if hour < 0.0
            || hour > 24.0
            || min < 0.0
            || min > 60.0
            || temperature < 50.0
            || temperature > 300.0
        {
            bail!("Invalid hour, minute or temperature of: {transition}");
        }
        if preset != 2.0 && preset != 3.0 {
            bail!("Invalid preset (2 = eco, 3 = comfort) of: {transition}");
        }
        let minutes = js::to_int32(hour * 60.0 + min);
        payload.extend([
            byte(f64::from(((minutes & 3840) >> 8) + 192)),
            byte(f64::from(minutes & 255)),
            byte(preset * 16.0),
            byte(temperature),
        ]);
    }
    Ok(payload)
}

/// `thermostatScheduleDayMultiDP_TRV603WZ.from`: `[metadata, count, (hour * 10 + minute / 10,
/// temperature * 2) x count / 2]`.
pub(super) fn trv603wz_from(v: &[u8]) -> String {
    if v.len() < 4 {
        return String::new();
    }
    let count = usize::from(v[1]);
    (0..count)
        .step_by(2)
        .map(|i| {
            let (time, therm) = (int_at(v, 2 + i), int_at(v, 3 + i));
            format!(
                "{}:{}/{}",
                two((time / 10.0).floor()),
                two((time % 10.0) * 10.0),
                js::to_fixed(therm / 2.0, 1)
            )
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// A segment `HH:MM/TT.T` (herdsman's `/^(\d{2}):(\d{2})\/(\d{1,2}(?:\.5|\.0)?)$/`).
fn trv603wz_segment(segment: &str) -> Option<(f64, f64, f64)> {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let (time, temp) = segment.split_once('/')?;
    let (hour, minute) = time.split_once(':')?;
    if hour.len() != 2 || minute.len() != 2 || !digits(hour) || !digits(minute) {
        return None;
    }
    let whole = match temp.split_once('.') {
        Some((w, "5" | "0")) => w,
        Some(_) => return None,
        None => temp,
    };
    if !(1..=2).contains(&whole.len()) || !digits(whole) {
        return None;
    }
    let number = |s: &str| s.parse::<f64>().ok();
    Some((number(hour)?, number(minute)?, number(temp)?))
}

/// `thermostatScheduleDayMultiDP_TRV603WZ.to`
pub(super) fn trv603wz_to(v: &Json) -> Result<Vec<u8>> {
    let Some(text) = v.as_str() else {
        bail!("v.split is not a function");
    };
    let parts: Vec<&str> = text.split_whitespace().collect();
    // the observed metadata, then the number of bytes that follow
    let mut payload = vec![7, byte(f64::from(u32::try_from(parts.len() * 2)?))];
    for segment in parts {
        let Some((hour, minute, therm)) = trv603wz_segment(segment) else {
            bail!("Invalid schedule segment \"{segment}\", expected format \"HH:MM/TT.T\"");
        };
        if hour >= 24.0 {
            bail!(
                "Invalid hour \"{}\" in schedule segment \"{segment}\", must be 0-23",
                js::number_to_string(hour)
            );
        }
        if minute > 59.0 {
            bail!(
                "Invalid minute \"{}\" in schedule segment \"{segment}\", must be 0-59",
                js::number_to_string(minute)
            );
        }
        payload.extend([
            byte(hour * 10.0 + minute / 10.0),
            byte(js::math_round(therm * 2.0)),
        ]);
    }
    Ok(payload)
}

const U16_BE: IntFormat = IntFormat::unsigned(2, Endian::Big);
/// The bytes of one schedule of `thermostatSchedule`.
const SCHEDULE_LEN: usize = 12;
/// The day bits of `thermostatSchedule`, Sunday first.
const WEEK_DAYS: [&str; 7] = [
    "sunday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
];

/// `thermostatSchedule.from`: 12 bytes per schedule.
pub(super) fn schedules_from(v: &[u8]) -> Result<Json> {
    let mut schedules = Vec::new();
    for b in v.chunks(SCHEDULE_LEN) {
        let word = |offset| read_int(b, offset, U16_BE);
        #[expect(clippy::cast_precision_loss, reason = "16 bit values")]
        let temperature_f = (word(3)? - 0x8000) as f64 / 10.0;
        let time = |m: i64| json!({"hour": m / 60, "minute": m % 60});
        let (start, end) = (time(word(5)?), time(word(7)?));
        let mask = b.get(9).copied().unwrap_or_default();
        let mut week_days = Payload::new();
        for (bit, day) in WEEK_DAYS.iter().enumerate() {
            week_days.set(day, mask & (1 << bit) != 0);
        }
        schedules.push(json!({
            "enabled": b.get(1).is_some_and(|b| b & 0x80 != 0),
            "work_mode": if b.get(2) == Some(&0x02) { "cooling" } else { "heating" },
            "temperature_f": number_json(temperature_f),
            "start": start,
            "end": end,
            "week_days": week_days,
        }));
    }
    Ok(Json::Array(schedules))
}

/// `thermostatSchedule.to`: the schedules as base64 text.
pub(super) fn schedules_to(v: &Json) -> Result<String> {
    let Some(schedules) = v.as_array() else {
        bail!("schedules is not iterable");
    };
    let mut out = Vec::new();
    for schedule in schedules {
        let mut b = [0u8; SCHEDULE_LEN];
        let field = |k: &str| schedule.get(k).unwrap_or(&Json::Null);
        if js::truthy(field("enabled")) {
            b[1] |= 0x80;
        }
        b[2] = if field("work_mode").as_str() == Some("cooling") {
            0x02
        } else {
            0x00
        };
        let raw = js::to_int32(js::math_round(js::number(field("temperature_f")) * 10.0) + 32768.0);
        write_int(&mut b, &json!(raw & 0xffff), 3, U16_BE)?;
        let minutes = |k: &str| {
            let t = field(k);
            let part = |p: &str| t.get(p).map_or(f64::NAN, js::number);
            number_json(part("hour") * 60.0 + part("minute"))
        };
        write_int(&mut b, &minutes("start"), 5, U16_BE)?;
        write_int(&mut b, &minutes("end"), 7, U16_BE)?;
        let days = field("week_days");
        for (bit, day) in WEEK_DAYS.iter().enumerate() {
            if days.get(*day).is_some_and(js::truthy) {
                b[9] |= 1 << bit;
            }
        }
        b[10] = 0x02;
        b[11] = b[..10].iter().fold(0u8, |sum, x| sum.wrapping_add(*x));
        out.extend(b);
    }
    Ok(base64(&out))
}

/// `(v[0] << 24) | (v[1] << 16) | (v[2] << 8) | v[3]`: a signed 32 bit number.
fn int32_be(v: &[u8]) -> i64 {
    i64::from(i32::from_be_bytes([v[0], v[1], v[2], v[3]]))
}

/// `YYYY/MM/DD HH:MM` of a Unix time in UTC.
fn utc_text(seconds: i64) -> String {
    chrono::DateTime::from_timestamp(seconds, 0).map_or_else(
        || "NaN/NaN/NaN NaN:NaN".to_string(),
        |d| d.format("%Y/%m/%d %H:%M").to_string(),
    )
}

/// `thermostatHolidayStartStopUnixTS.from`: two big endian Unix times, as
/// `"YYYY/MM/DD HH:MM | YYYY/MM/DD HH:MM"`; "" unless 8 bytes.
pub(super) fn holiday_unix_from(v: &[u8]) -> String {
    if v.len() != 8 {
        return String::new();
    }
    format!(
        "{} | {}",
        utc_text(int32_be(&v[..4])),
        utc_text(int32_be(&v[4..]))
    )
}

/// `Math.floor(Date.UTC(y, m - 1, d, h, min) / 1000)`: months, days, hours and minutes past
/// their range carry over; NaN when a part isn't a number.
fn date_utc(y: f64, m: f64, d: f64, h: f64, min: f64) -> Option<i64> {
    let parts = [y, m, d, h, min];
    if parts.iter().any(|p| !p.is_finite()) {
        return None;
    }
    #[expect(
        clippy::cast_possible_truncation,
        reason = "ToIntegerOrInfinity of finite parts"
    )]
    let [y, m, d, h, min] = parts.map(|p| p.trunc() as i64);
    // years 0..99 are 1900..1999
    let y = if (0..=99).contains(&y) { 1900 + y } else { y };
    let month = m - 1;
    let year = i32::try_from(y + month.div_euclid(12)).ok()?;
    let first =
        chrono::NaiveDate::from_ymd_opt(year, u32::try_from(month.rem_euclid(12) + 1).ok()?, 1)?;
    let base = first.and_hms_opt(0, 0, 0)?.and_utc().timestamp();
    Some(base + (d - 1) * 86_400 + h * 3_600 + min * 60)
}

/// `thermostatHolidayStartStopUnixTS.to`: `"YYYY/MM/DD HH:MM | YYYY/MM/DD HH:MM"` to two big
/// endian Unix times.
pub(super) fn holiday_unix_to(v: &Json) -> Result<Vec<u8>> {
    let Some(text) = v.as_str() else {
        bail!("v.split is not a function");
    };
    let mut payload = Vec::with_capacity(8);
    let mut halves = text.split('|').map(str::trim);
    for _ in 0..2 {
        let Some(s) = halves.next() else {
            bail!("Cannot read properties of undefined (reading 'split')");
        };
        let mut parts = s.split(' ');
        let date = parts.next().unwrap_or_default();
        let Some(time) = parts.next() else {
            bail!("Cannot read properties of undefined (reading 'split')");
        };
        let numbers = |text: &str, sep: char| -> Vec<f64> {
            text.split(sep).map(|p| js::number(&json!(p))).collect()
        };
        let at = |list: &[f64], i: usize| list.get(i).copied().unwrap_or(f64::NAN);
        let (ymd, hm) = (numbers(date, '/'), numbers(time, ':'));
        // NaN shifts to 0
        let unix = date_utc(
            at(&ymd, 0),
            at(&ymd, 1),
            at(&ymd, 2),
            at(&hm, 0),
            at(&hm, 1),
        )
        .map_or(0, |s| js::to_int32(s as f64));
        payload.extend(unix.to_be_bytes());
    }
    Ok(payload)
}
