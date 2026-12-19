//! `w600WeeklySchedule()`: the schedule of each day as a text (`08:00/home, 19:00/away`), kept
//! as a draft until `save_schedule` uploads all of them ([`super::upload`]).

use std::sync::Arc;

use anyhow::{Result, bail};
use serde_json::{Value as Json, json};

use super::image::{Record, build};
use super::upload::{Operation, Status, ensure_none, responders, stage, state as upload_state};
use super::{LUMI, PRESETS, attr, attribute, normalize, parse_name, safe_read};
use crate::converters::fz;
use crate::exposes::{Expose, access};
use crate::{
    Action, DeviceEvent, DeviceStore, EventHook, Extend, Fields, Meta, Payload, REPORT, SetMeta,
    SetResult, ToZigbee,
};
use model::database::DeviceRecord;

/// The days' properties, from bit 0 of a record's day mask.
const DAYS: [(&str, &str); 7] = [
    ("Sunday", "weekly_schedule_sunday"),
    ("Monday", "weekly_schedule_monday"),
    ("Tuesday", "weekly_schedule_tuesday"),
    ("Wednesday", "weekly_schedule_wednesday"),
    ("Thursday", "weekly_schedule_thursday"),
    ("Friday", "weekly_schedule_friday"),
    ("Saturday", "weekly_schedule_saturday"),
];

/// The text of each day.
type Draft = [String; 7];

/// The draft edited or saved last (`w600WeeklyScheduleDraft`).
const STORE: &str = "w600WeeklyScheduleDraft";

/// `getCachedW600WeeklyScheduleDraft`: the draft kept, else the state's texts.
fn cached(device: &DeviceRecord, store: &DeviceStore, state: &Payload) -> Draft {
    let kept = store.with(device.ieee_addr, STORE, |d: &mut Option<Draft>| d.clone());
    kept.unwrap_or_else(|| {
        DAYS.map(|(_, property)| state.get_str(property).unwrap_or_default().to_string())
    })
}

fn keep(meta: &Meta, draft: Draft) {
    (meta.store).with(meta.device.ieee_addr, STORE, |d: &mut Option<Draft>| {
        *d = Some(draft);
    });
}

fn day_state(text: &str) -> Json {
    if text.is_empty() {
        Json::Null
    } else {
        json!(text)
    }
}

/// `buildW600WeeklyScheduleStatePayload`
fn draft_state(draft: &Draft) -> Payload {
    (DAYS.iter().zip(draft))
        .map(|((_, property), text)| ((*property).to_string(), day_state(text)))
        .collect()
}

/// `formatW600ScheduleTime`
fn time(minutes: u16) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// `/^([0-9]|[01]\d|2[0-3]):([0-5]\d)\/(.+)$/`: the minutes and the preset's name.
fn transition(text: &str) -> Option<(u16, &str)> {
    let (hours, rest) = text.split_once(':')?;
    let (minutes, preset) = rest.split_once('/')?;
    let number = |text: &str, digits: std::ops::RangeInclusive<usize>, max: u16| {
        let valid = digits.contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
        let number = valid.then(|| text.parse::<u16>().ok()).flatten();
        number.filter(|n| *n <= max)
    };
    let minutes = number(hours, 1..=2, 23)? * 60 + number(minutes, 2..=2, 59)?;
    (!preset.is_empty()).then_some((minutes, preset))
}

/// `parseW600ScheduleDayTransitions`: the entries of a day by time.
fn parse_day(value: &Json, key: &str) -> Result<Vec<(u16, &'static str)>> {
    let Some(text) = value.as_str() else {
        bail!("{key} must be a string");
    };
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    if compact.is_empty() {
        return Ok(vec![]);
    }
    if compact.split(',').any(str::is_empty) {
        bail!("{key} must use comma-delimited entries in the format HH:MM/preset");
    }
    let names = PRESETS.map(|(name, _)| name);
    let mut transitions: Vec<(u16, &'static str)> = vec![];
    for part in compact.split(',') {
        let Some((minutes, preset)) = transition(part) else {
            bail!(
                "{key} entries must use the format H:MM/preset or HH:MM/preset, for example \
                 08:00/home"
            );
        };
        if transitions.iter().any(|(m, _)| *m == minutes) {
            let time = time(minutes);
            bail!("{key} cannot contain multiple entries for {time}");
        }
        transitions.push((minutes, parse_name(&json!(preset), &names, key)?));
    }
    transitions.sort_unstable();
    Ok(transitions)
}

/// `formatW600ScheduleDayTransitions`
fn format_day(transitions: &[(u16, &str)]) -> String {
    let entries: Vec<String> = (transitions.iter())
        .map(|(minutes, preset)| format!("{}/{preset}", time(*minutes)))
        .collect();
    entries.join(", ")
}

fn set_day(key: &str, value: &Json, set: &SetMeta) -> Result<SetResult> {
    set.assert_endpoint()?;
    let mut draft = cached(set.meta.device, set.meta.store, set.meta.state);
    let text = format_day(&parse_day(value, key)?);
    let state = Payload::from_iter([(key.to_string(), day_state(&text))]);
    for ((_, property), day) in DAYS.iter().zip(&mut draft) {
        if *property == key {
            day.clone_from(&text);
        }
    }
    keep(&set.meta, draft);
    Ok(SetResult {
        state,
        ..Default::default()
    })
}

/// `parseW600ScheduleTriggerValue`
fn assert_trigger(value: &Json, key: &str) -> Result<()> {
    const TRIGGERS: [&str; 8] = [
        "trigger", "press", "pressed", "start", "save", "clear", "true", "1",
    ];
    let named = normalize(value).is_some_and(|v| TRIGGERS.contains(&v.as_str()));
    if named || *value == json!(true) || value.as_f64() == Some(1.0) {
        return Ok(());
    }
    bail!("{key} must be one of: trigger, press, start")
}

/// Keeps `draft` and uploads it as `records`.
fn upload(
    meta: &Meta,
    draft: Draft,
    records: &[Record],
    operation: Operation,
) -> Result<SetResult> {
    let image = build(records)?;
    let mut state = draft_state(&draft);
    keep(meta, draft);
    tracing::info!(
        "Staged W600 {} for {} with {} entries ({} bytes)",
        operation.describe(),
        meta.device.ieee_addr,
        records.len(),
        image.len()
    );
    let actions = stage(meta, image, operation);
    state.extend(upload_state(meta.device, meta.store));
    Ok(SetResult { actions, state })
}

fn save(key: &str, value: &Json, set: &SetMeta) -> Result<SetResult> {
    set.assert_endpoint()?;
    assert_trigger(value, key)?;
    ensure_none(&set.meta)?;
    let mut draft = cached(set.meta.device, set.meta.store, set.meta.state);
    let mut records = vec![];
    // `normalizeW600WeeklyScheduleDraft`
    for (day, ((_, property), text)) in DAYS.iter().zip(&mut draft).enumerate() {
        let value = match set.message.get(*property) {
            Some(Json::Null) => json!(""),
            Some(value) => value.clone(),
            None => json!(text),
        };
        let transitions = parse_day(&value, property)?;
        *text = format_day(&transitions);
        records.extend(transitions.iter().map(|(minutes, preset)| Record {
            day_mask: 1 << day,
            minutes: *minutes,
            preset: (PRESETS.iter().find(|(name, _)| name == preset)).map_or(0, |(_, id)| *id),
        }));
    }
    records.sort_unstable();
    upload(&set.meta, draft, &records, Operation::Save)
}

fn clear(key: &str, value: &Json, set: &SetMeta) -> Result<SetResult> {
    set.assert_endpoint()?;
    assert_trigger(value, key)?;
    ensure_none(&set.meta)?;
    upload(&set.meta, Draft::default(), &[], Operation::Clear)
}

/// The drafts and the upload's status are in the state from the start.
fn seed() -> EventHook {
    EventHook {
        events: vec![
            DeviceEvent::Start,
            DeviceEvent::Joined,
            DeviceEvent::Interview,
        ],
        actions: vec![Action::for_device(|device, store, state| {
            let mut seeded = draft_state(&cached(device, store, state));
            seeded.extend(upload_state(device, store));
            vec![Action::CacheState(seeded)]
        })],
        ..Default::default()
    }
}

fn exposes() -> Vec<Expose> {
    let trigger = |name: &str, label: &str, description: &str| {
        Expose::enumeration(name, access::SET, vec![json!("trigger")])
            .with_label(label)
            .with_description(description)
            .with_category("config")
    };
    let mut exposes: Vec<Expose> = (DAYS.iter())
        .map(|(day, property)| {
            Expose::text(property, access::STATE_SET)
                .with_label(&format!("{day} schedule"))
                .with_description(
                    "Staged weekly schedule for this day. Use comma-delimited entries in the \
                     format HH:MM/preset, for example '08:00/home, 19:00/vacation'. Editing the \
                     text fields does not upload anything until Save schedule is triggered.",
                )
                .with_category("config")
        })
        .collect();
    let statuses = Status::ALL.map(|s| json!(s.as_str())).to_vec();
    exposes.extend([
        Expose::enumeration("schedule_upload_status", access::STATE, statuses)
            .with_label("Schedule upload status")
            .with_description(
                "Current state of the custom OTA transfer used to upload the weekly schedule to \
                 the thermostat.",
            )
            .with_category("diagnostic"),
        trigger(
            "save_schedule",
            "Save schedule",
            "Upload the weekly schedule to the thermostat",
        ),
        trigger(
            "clear_schedule",
            "Clear schedule",
            "Clear all weekly schedule inputs and upload an empty schedule to the thermostat",
        ),
    ]);
    exposes
}

pub fn weekly_schedule() -> Extend {
    let upload_status = fz(
        LUMI,
        REPORT,
        vec![],
        Arc::new(|msg, meta| {
            attribute(msg, attr::SCHEDULE)?;
            Some(upload_state(meta.device, meta.store))
        }),
    );
    let read_schedule = EventHook {
        events: vec![DeviceEvent::Start],
        actions: vec![safe_read(&[attr::SCHEDULE])],
        ..Default::default()
    };
    Extend {
        exposes: exposes(),
        from_zigbee: vec![upload_status],
        to_zigbee: vec![
            ToZigbee::new(DAYS.map(|(_, property)| property)).on_set(set_day),
            ToZigbee::new(["save_schedule"]).on_set(save),
            ToZigbee::new(["clear_schedule"]).on_set(clear),
        ],
        responders: responders(),
        on_event: vec![seed(), read_schedule],
        ..Default::default()
    }
}
