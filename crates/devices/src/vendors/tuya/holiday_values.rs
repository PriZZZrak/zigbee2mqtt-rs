//! herdsman's Tuya holiday value converters (lib/tuya.ts, devices/tuya.ts) that hold a start and
//! an end: `thermostatHolidayStartStopUnixTS`, AR331Pro's `ar331ProHolidayTimeConverter` and
//! `PO_BOCO_ELEC_holiday`.

use anyhow::{Result, bail};
use chrono::{Duration, Local, NaiveDateTime};
use serde_json::{Value as Json, json};

use crate::utils::local_to_utc;
use protocol::js;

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

/// `"YYYY/MM/DD HH:MM | YYYY/MM/DD HH:MM"` (UTC) as two Unix times, int32.
fn unix_range(v: &Json) -> Result<[i32; 2]> {
    let Some(text) = v.as_str() else {
        bail!("v.split is not a function");
    };
    let mut range = [0; 2];
    let mut halves = text.split('|').map(str::trim);
    for unix in &mut range {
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
        *unix = date_utc(
            at(&ymd, 0),
            at(&ymd, 1),
            at(&ymd, 2),
            at(&hm, 0),
            at(&hm, 1),
        )
        .map_or(0, |s| js::to_int32(s as f64));
    }
    Ok(range)
}

/// `thermostatHolidayStartStopUnixTS.to`: two big endian Unix times.
pub(super) fn holiday_unix_to(v: &Json) -> Result<Vec<u8>> {
    let [start, end] = unix_range(v)?;
    Ok([start.to_be_bytes(), end.to_be_bytes()].concat())
}

/// `ar331ProHolidayTimeConverter.from` (AR331Pro): a prefix byte, then two little endian Unix
/// times; "" for fewer than 9 bytes.
pub(super) fn holiday_unix_le_from(v: &[u8]) -> String {
    let Some(&[_, a0, a1, a2, a3, b0, b1, b2, b3]) = v.get(..9) else {
        return String::new();
    };
    let time = |b| utc_text(u32::from_le_bytes(b).into());
    format!("{} | {}", time([a0, a1, a2, a3]), time([b0, b1, b2, b3]))
}

/// `ar331ProHolidayTimeConverter.to`
pub(super) fn holiday_unix_le_to(v: &Json) -> Result<Vec<u8>> {
    let [start, end] = unix_range(v)?;
    Ok([&[0], &start.to_le_bytes()[..], &end.to_le_bytes()[..]].concat())
}

/// The modes of PO-BOCO-ELEC's pilot wire, by number.
const PILOT_WIRE_MODES: [&str; 6] = [
    "comfort",
    "comfort_-1",
    "comfort_-2",
    "eco",
    "antifrost",
    "off",
];

/// The number of a pilot wire mode.
pub(super) fn pilot_wire_mode(name: &str) -> Option<u8> {
    let i = PILOT_WIRE_MODES.iter().position(|m| *m == name)?;
    u8::try_from(i).ok()
}

/// The name of pilot wire mode `n`.
pub(super) fn pilot_wire_mode_name(n: u8) -> Option<&'static str> {
    PILOT_WIRE_MODES.get(usize::from(n)).copied()
}

/// `PO_BOCO_ELEC_holiday.from`: year (from 2000), month, day, hour and minute of the local
/// start, the mode, 0, then the duration in hours.
pub(super) fn pilot_wire_holiday_from(v: &[u8]) -> Result<String> {
    let Some(&[year, month, day, hour, minute, mode, _, hours]) = v.get(..8) else {
        bail!("Cannot read properties of undefined (reading 'toString')");
    };
    let start = format!("2{year:03}/{month:02}/{day:02} {hour:02}:{minute:02}");
    // `new Date(..)`, then `setHours(getHours() + diffHours)`: local wall clock times
    let wall = |t: NaiveDateTime| local_to_utc(t).with_timezone(&Local).naive_local();
    let end = civil([
        2000 + i32::from(year),
        month.into(),
        day.into(),
        hour.into(),
        minute.into(),
    ])
    .map(|t| wall(wall(t) + Duration::hours(hours.into())))
    .map_or_else(
        || "NaN/NaN/NaN NaN".to_string(),
        |t| t.format("%Y/%m/%d %H").to_string(),
    );
    let mode = pilot_wire_mode_name(mode).unwrap_or("undefined");
    Ok(format!("{start} | {end}:{minute:02} | {mode}"))
}

/// The digits of `text` after `template` (`d` is a digit, `_` a white space, anything else
/// itself), and the rest of it.
fn digits<'a>(text: &'a str, template: &str) -> Option<(Vec<i32>, &'a str)> {
    let mut chars = text.chars();
    let mut numbers = vec![];
    let mut in_number = false;
    for t in template.chars() {
        let c = chars.next()?;
        match t {
            'd' => {
                let digit = i32::try_from(c.to_digit(10)?).ok()?;
                if !in_number {
                    numbers.push(0);
                }
                *numbers.last_mut()? = numbers.last()? * 10 + digit;
            }
            '_' if c.is_whitespace() => {}
            t if t == c => {}
            _ => return None,
        }
        in_number = t == 'd';
    }
    Some((numbers, chars.as_str()))
}

/// `PO_BOCO_ELEC_holiday.to`
pub(super) fn pilot_wire_holiday_to(v: &Json) -> Result<Vec<u8>> {
    let text = js::string(v);
    // the regular expression is anchored at the end only
    let matched = text.char_indices().find_map(|(i, _)| {
        let (n, mode) = digits(&text[i..], "dddd/dd/dd_dd:dd | dddd/dd/dd_dd:dd | ")?;
        Some((n, pilot_wire_mode(mode)?))
    });
    let Some((n, mode)) = matched else {
        bail!(
            "Invalid syntax. Should be`startYear/startMonth/startDay startHours:startMinutes | \
             endYear/endMonth/endDay endHours:endMinutes  | mode`. \
             For example: `2024/12/12 09:00 | 2024/12/14 10:00 | comfort`"
        );
    };
    // herdsman takes the start's minutes for the end too
    let start = civil([n[0], n[1], n[2], n[3], n[4]]).map(local_to_utc);
    let end = civil([n[5], n[6], n[7], n[8], n[4]]).map(local_to_utc);
    let hours = match (start, end) {
        (Some(start), Some(end)) if (end - start).abs() > Duration::hours(255) => {
            bail!("You cannot set an interval superior at 255 hours.")
        }
        (Some(start), Some(end)) if start > end => bail!("You cannot set a negative interval."),
        (Some(start), Some(end)) => (end - start).num_hours(),
        _ => 0,
    };
    let byte = |n: i32| js::to_uint8(n.into());
    Ok(vec![
        byte(n[0] % 100),
        byte(n[1]),
        byte(n[2]),
        byte(n[3]),
        byte(n[4]),
        mode,
        0,
        u8::try_from(hours)?,
    ])
}

/// `new Date(year, month - 1, day, hour, minute)` as a wall clock time: parts past their range
/// carry over.
fn civil([y, m, d, h, min]: [i32; 5]) -> Option<NaiveDateTime> {
    let seconds = date_utc(y.into(), m.into(), d.into(), h.into(), min.into())?;
    Some(chrono::DateTime::from_timestamp(seconds, 0)?.naive_utc())
}
