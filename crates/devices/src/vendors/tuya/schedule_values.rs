//! herdsman's Tuya schedule value converters (lib/tuya.ts) of single devices:
//! `thermostatScheduleDaySingleDP` (TV02), `thermostatScheduleDayMultiDP_TRV602Z(_WithDayNumber)`,
//! `thermostatScheduleDayMultiDP_TRV603WZ`, `thermostatSchedule` (base64 schedules),
//! `PO_BOCO_ELEC_schedule` and the fan coil thermostats' `schedule` / `schedule_text`.

use anyhow::{Result, bail};
use serde_json::{Value as Json, json};

use super::holiday_values::{pilot_wire_mode, pilot_wire_mode_name};
use crate::number::number_json;
use crate::utils::assert_string;
use crate::{Payload, PayloadExt};
use protocol::js;
use protocol::js::buffer::{Endian, IntFormat, base64, read_int, write_int};

/// `String(n).padStart(2, "0")`
fn two(n: f64) -> String {
    format!("{:0>2}", js::number_to_string(n))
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
        // not a range `contains`: NaN passes the comparisons, as in herdsman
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
        payload.extend([js::to_uint8((h * 60.0 + m) / 10.0), hi, lo]);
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
        // not a range `contains`: NaN passes the comparisons, as in herdsman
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
            js::to_uint8(f64::from(((minutes & 3840) >> 8) + 192)),
            js::to_uint8(f64::from(minutes & 255)),
            js::to_uint8(preset * 16.0),
            js::to_uint8(temperature),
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
    let mut payload = vec![7, js::to_uint8(f64::from(u32::try_from(parts.len() * 2)?))];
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
            js::to_uint8(hour * 10.0 + minute / 10.0),
            js::to_uint8(js::math_round(therm * 2.0)),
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

/// The schedule of the fan coil thermostats (BAC-002-ALZB, ST001), `from`: `[hour, minute,
/// temperature * 2]` segments, four each for the weekdays, Saturday and Sunday.
pub(super) fn week_segments_from(v: &[u8]) -> String {
    let day = |from: usize| {
        let segments = v.get(from..).unwrap_or_default();
        let mut text = String::new();
        for (i, b) in segments.iter().take(12).enumerate() {
            text += &match i % 3 {
                0 => format!("{}{b:02}", if i > 0 { " " } else { "" }),
                1 => format!(":{b:02}"),
                _ => format!("/{}", js::number_to_string(f64::from(*b) / 2.0)),
            };
        }
        text
    };
    format!("{} {} {}", day(0), day(12), day(24)).trim().into()
}

/// A segment at the start of `b`, its bytes and its length:
/// `(?<h>[01][0-9]|2[0-3]):(?<m>[0-5][0-9])\/(?<t>[0-3]?[0-9](\.[0,5])?)`.
fn week_segment(b: &[u8]) -> Option<([u8; 3], usize)> {
    let digit = |i: usize| b.get(i).filter(|c| c.is_ascii_digit()).map(|c| c - b'0');
    let is = |i: usize, c: u8| b.get(i) == Some(&c);
    let (hour, minute) = (digit(0)? * 10 + digit(1)?, digit(3)? * 10 + digit(4)?);
    if hour > 23 || !is(2, b':') || minute > 59 || !is(5, b'/') {
        return None;
    }
    let first = digit(6)?;
    let (mut temperature, mut end) = match digit(7) {
        Some(second) if first <= 3 => (first * 10 + second, 8),
        _ => (first, 7),
    };
    temperature *= 2;
    if is(end, b'.') {
        match b.get(end + 1) {
            Some(b'0') => end += 2,
            Some(b'5') => (temperature, end) = (temperature + 1, end + 2),
            // `Number("20.,")` is NaN, the byte 0
            Some(b',') => (temperature, end) = (0, end + 2),
            _ => {}
        }
    }
    Some(([hour, minute, temperature], end))
}

/// `schedule_text.to`: the bytes of its 12 segments, `None` (nothing is sent) for any other
/// number of them.
pub(super) fn week_segments_to(v: &Json) -> Result<Option<Vec<u8>>> {
    let Some(text) = v.as_str() else {
        bail!("v.matchAll is not a function");
    };
    let (b, mut at, mut payload) = (text.as_bytes(), 0, vec![]);
    while at < b.len() {
        match week_segment(&b[at..]) {
            Some((segment, len)) => {
                payload.extend(segment);
                at += len;
            }
            None => at += 1,
        }
    }
    Ok((payload.len() == 36).then_some(payload))
}

/// `PO_BOCO_ELEC_schedule(day).from`: modes and the times (5 minute steps) they end at; bit 6 of
/// a mode is bit 8 of its time.
pub(super) fn pilot_wire_schedule_from(v: &[u8]) -> String {
    let mut parts = vec![];
    for pair in v.get(1..).unwrap_or_default().chunks(2) {
        let Some(mode) = pilot_wire_mode_name(pair[0] & 0x3f) else {
            break;
        };
        parts.push(mode.to_string());
        let Some(low) = pair.get(1) else { break };
        let time = (u32::from(pair[0] & 0x40) << 2) | u32::from(*low);
        // 24:00 ends the schedule, the remaining bytes are padding
        if time >= 288 {
            break;
        }
        parts.push(format!("{:02}:{:02}", time / 12, time % 12 * 5));
    }
    parts.join(" / ")
}

/// `PO_BOCO_ELEC_schedule(day).to`
pub(super) fn pilot_wire_schedule_to(v: &Json, day: u8) -> Result<Vec<u8>> {
    let Some(text) = v.as_str() else {
        bail!("v.split is not a function");
    };
    let mut payload = vec![80 + day];
    for item in text.split(" / ") {
        if let Some(mode) = pilot_wire_mode(item) {
            payload.push(mode);
            continue;
        }
        let mut time = item.split(':').map(|t| js::parse_int(&json!(t)));
        let (hours, minutes) = (time.next(), time.next());
        let total = hours.unwrap_or(f64::NAN) * 12.0 + (minutes.unwrap_or(f64::NAN) / 5.0).floor();
        if total > 0.0 {
            if total > 255.0
                && let Some(mode) = payload.last_mut()
            {
                *mode |= 0x40;
            }
            payload.push(js::to_uint8(total));
        }
    }
    Ok(payload)
}
