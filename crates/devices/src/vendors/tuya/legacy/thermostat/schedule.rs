//! `legacy.fromZigbee.tuya_thermostat_weekly_schedule_2` and
//! `legacy.toZigbee.tuya_thermostat_weekly_schedule`: one raw datapoint per day (ETOP), or
//! Saswell's single datapoint with a day bitmap.

use std::sync::Arc;

use anyhow::{Result, bail};
use serde_json::{Value as Json, json};

use super::super::super::CLUSTER;
use super::super::super::datapoints::data_value;
use super::super::{dp_of, dp_values};
use super::{dp, send_raw};
use crate::converters::fz;
use crate::{
    Fields, FromZigbee, Payload, PayloadExt, SetMeta, SetResult, ToZigbee, ZclMessage,
    command_types,
};
use protocol::js;

/// `constants.thermostatDayOfWeek`
const DAYS: [&str; 8] = [
    "sunday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
    "away_or_vacation",
];

/// `meta.thermostat.weeklySchedule*`: how the device takes its schedule.
#[derive(Clone, Debug, Default)]
pub struct WeeklySchedule {
    /// `weeklyScheduleMaxTransitions`
    pub max_transitions: usize,
    /// `weeklyScheduleSupportedModes`
    pub supported_modes: Vec<i64>,
    /// `weeklyScheduleFirstDayDpId`: the datapoint of the first day, the others follow
    pub first_day_dp: Option<u8>,
    /// `weeklyScheduleConversion: "saswell"`: one datapoint for every day, the days as a bitmap
    /// and the schedule mode before the transitions
    pub saswell: bool,
}

/// `{time, heating_setpoint}` of the transitions after `offset`, 4 bytes each.
fn transitions(data: &[Json], max: usize, offset: usize) -> Json {
    let at = |i: usize| data.get(i).map_or(f64::NAN, js::number);
    let word = |i: usize| at(i) * 256.0 + at(i + 1);
    let items = (0..max)
        .map(|i| {
            let index = i * 4 + offset;
            json!({
                "time": crate::number::number_json(word(index)),
                "heating_setpoint": js::to_fixed(word(index + 2) / 10.0, 1),
            })
        })
        .collect();
    Json::Array(items)
}

/// `legacy.fromZigbee.tuya_thermostat_weekly_schedule_2`: a day's datapoint.
fn weekly(msg: &ZclMessage, meta: &WeeklySchedule) -> Option<Payload> {
    let dp_value = dp_values(msg).next()?;
    let dp = dp_of(dp_value)?;
    let first = meta.first_day_dp?;
    if dp < first || dp >= first.saturating_add(7) {
        return None;
    }
    let day = DAYS[usize::from(dp - first) + 1];
    let value = data_value(dp_value);
    let data = value.as_array().map(Vec::as_slice).unwrap_or_default();
    let offset = usize::from(meta.saswell);
    let mut r = Payload::new();
    r.set(
        "weekly_schedule",
        json!({"days": [day], "transitions": transitions(data, meta.max_transitions, offset)}),
    );
    Some(r)
}

/// `legacy.fromZigbee.tuya_thermostat_weekly_schedule_2` (`meta.thermostat`)
pub fn fz_weekly_schedule(meta: WeeklySchedule) -> FromZigbee {
    let types = command_types(["dataResponse", "dataReport"]);
    fz(
        CLUSTER,
        types,
        vec![],
        Arc::new(move |msg, _| weekly(msg, &meta)),
    )
}

/// `transitionToData`: minutes since midnight and tenths of a degree, big endian.
fn transition_bytes(transition: &Json) -> [u8; 4] {
    let field = |k: &str| transition.get(k).map_or(f64::NAN, js::number);
    let minutes = js::to_int32(field("transitionTime"));
    let setpoint = js::to_int32((field("heatSetpoint") * 10.0).floor());
    let [_, _, m_hi, m_lo] = minutes.to_be_bytes();
    let [_, _, s_hi, s_lo] = setpoint.to_be_bytes();
    [m_hi, m_lo, s_hi, s_lo]
}

/// The datapoint and data of one day of the schedule.
fn day_payload(day: &Json, meta: &WeeklySchedule, device: &str) -> Result<(u8, Vec<u8>)> {
    let int = |k: &str| js::parse_int(day.get(k).unwrap_or(&Json::Null));
    let (dayofweek, numoftrans, mode) = (int("dayofweek"), int("numoftrans"), int("mode"));
    let Some(mut list) = day.get("transitions").and_then(Json::as_array).cloned() else {
        bail!("daySchedule.transitions is not iterable");
    };
    if !meta.supported_modes.iter().any(|m| *m as f64 == mode) {
        bail!(
            "Invalid mode: {} for device {device}",
            js::number_to_string(mode)
        );
    }
    let (len, numoftrans_text) = (list.len(), js::number_to_string(numoftrans));
    #[expect(clippy::cast_precision_loss, reason = "a short list")]
    if numoftrans != len as f64 {
        bail!(
            "Invalid numoftrans provided. Real: {len} provided {numoftrans_text} for device {device}"
        );
    }
    if len > meta.max_transitions {
        bail!(
            "Too more transitions provided. Provided: {len} but supports only {numoftrans_text} \
             for device {device}"
        );
    }
    if len < meta.max_transitions {
        tracing::warn!(
            "Padding transitions from {len} to {} with last item for device {device}",
            meta.max_transitions
        );
        let last = list.last().cloned().unwrap_or_default();
        list.resize(meta.max_transitions, last);
    }
    let mut payload = Vec::new();
    if meta.saswell {
        // the day's bit (`1 << (dayofweek - 1)`) and the 7 day schedule mode
        let shift = js::to_uint32(dayofweek - 1.0) & 31;
        payload.extend([(1u32 << shift).to_le_bytes()[0], 4]);
    }
    for t in &list {
        payload.extend(transition_bytes(t));
    }
    let dp = if meta.saswell {
        dp::SASWELL_SCHEDULE_SET
    } else {
        let Some(first) = meta.first_day_dp else {
            bail!("weeklyScheduleFirstDayDpId is not set");
        };
        u8::try_from(js::to_uint32(f64::from(first) - 1.0 + dayofweek) & 0xff)?
    };
    Ok((dp, payload))
}

/// `legacy.toZigbee.tuya_thermostat_weekly_schedule`: `{<any>: {dayofweek, numoftrans, mode,
/// transitions: [{transitionTime, heatSetpoint}]}, ..}`, a datapoint per day.
fn set_weekly(value: &Json, set: &SetMeta, meta: &WeeklySchedule) -> Result<SetResult> {
    let device = set
        .meta
        .options
        .get_str("friendly_name")
        .unwrap_or("undefined");
    let days: Vec<&Json> = match value {
        Json::Object(o) => o.values().collect(),
        Json::Array(a) => a.iter().collect(),
        _ => vec![],
    };
    let mut actions = Vec::new();
    for day in days {
        let (dp, payload) = day_payload(day, meta, device)?;
        actions.push(send_raw(dp, &payload)?);
    }
    Ok(SetResult {
        actions,
        state: Payload::new(),
    })
}

/// `legacy.toZigbee.tuya_thermostat_weekly_schedule` (`meta.thermostat`)
pub fn tz_weekly_schedule(meta: WeeklySchedule) -> ToZigbee {
    ToZigbee::new(["weekly_schedule"]).on_set(move |_, value, set| set_weekly(value, set, &meta))
}
