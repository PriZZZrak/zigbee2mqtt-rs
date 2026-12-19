//! W600 (WT-A03E): what goes on over several messages. The expected frames and states are what
//! herdsman-converters 26.139.0's converters gave for the same steps in node.

use protocol::types::Ieee;
use serde_json::json;

use super::*;
use crate::tests::live::{Failed, Live};
use crate::utils::{advance_clock, date_now};

fn w600() -> Live {
    let mut dev = DeviceRecord {
        ieee_addr: Ieee(0x54ef_4410_0012_3456),
        ..device("lumi.airrtc.aeu005")
    };
    dev.ep_list = vec![1];
    // hvacThermostat and manuSpecificLumi
    dev.endpoint_mut(1).in_cluster_list = vec![0x0201, 0xfcc0];
    Live::new(dev)
}

fn report(values: Json) -> ZclMessage {
    msg("manuSpecificLumi", "attributeReport", values)
}

fn hex(bytes: &Json) -> String {
    let bytes: Vec<u8> = serde_json::from_value(bytes.clone()).expect("bytes");
    protocol::js::buffer::hex(&bytes)
}

/// A genOta request for the schedule's image, with `values` over its own.
fn ota(command: &str, values: Json) -> ZclMessage {
    let mut request =
        data(json!({"manufacturerCode": 4447, "imageType": 0x1400, "fileVersion": 0x100}));
    request.extend(data(values));
    msg("genOta", command, Json::Object(request))
}

/// The name and the payload of the only response sent.
fn response(live: &mut Live) -> (String, Json) {
    let sent = live.sent();
    let [response] = sent.as_slice() else {
        panic!("one response: {sent:?}");
    };
    assert_eq!(response["response"], "genOta");
    let name = response["name"].as_str().expect("a name").to_string();
    (name, response["payload"].clone())
}

const IMAGE: &str = "1ef1ee0b0001380000005f110014000100000200524f55544552582d454e435259505445444f303000000000000000000000\
    00008a00000006f04c0000004f0100003e000000000059ee7768000000000000000001040100000000000000000004534348\
    3203011c02010100000000000000027701010100000000000000024605010300000000000000";

const QUERY: &str = "commandQueryNextImageRequest";
const BLOCK: &str = "commandImageBlockRequest";
const END: &str = "commandUpgradeEndRequest";

fn status(status: &str) -> Json {
    json!({"schedule_upload_status": status})
}

#[test]
fn weekly_schedule_is_downloaded_as_an_ota_image() {
    let mut live = w600();
    let message = json!({
        "save_schedule": "trigger",
        "weekly_schedule_sunday": "9:00/home",
        "weekly_schedule_monday": "22:30/sleep,6:15/home",
    });
    let state = live.set_in("save_schedule", message).unwrap();
    assert_eq!(state["weekly_schedule_monday"], "06:15/home, 22:30/sleep");
    assert_eq!(state["weekly_schedule_tuesday"], Json::Null);
    assert_eq!(state["schedule_upload_status"], "staged");
    let notify = json!({
        "response": "genOta", "name": "imageNotify", "options": {"sendPolicy": "immediate"},
        "payload": {"payloadType": 0, "queryJitter": 48},
    });
    assert_eq!(live.sent(), [notify]);
    let error = live.set("clear_schedule", json!("trigger")).unwrap_err();
    assert_eq!(
        error.to_string(),
        "A weekly schedule upload is already active (staged) for save schedule upload. Wait for \
         it to finish before starting another save or clear."
    );

    live.receive(&ota(QUERY, json!({"imageType": 1})));
    let refused = |name: &str, status: u8| (name.to_string(), json!({"status": status}));
    assert_eq!(response(&mut live), refused("queryNextImageResponse", 152));
    assert!(live.published().is_empty());
    live.receive(&ota(QUERY, json!({})));
    let (name, payload) = response(&mut live);
    let expected = json!({"status": 0, "manufacturerCode": 4447, "imageType": 5120,
        "fileVersion": 256, "imageSize": 138});
    assert_eq!(
        (name.as_str(), payload),
        ("queryNextImageResponse", expected)
    );
    assert_eq!(live.published(), [status("in_progress")]);

    live.receive(&ota(BLOCK, json!({"fileVersion": 1})));
    assert_eq!(response(&mut live), refused("imageBlockResponse", 150));
    let mut image = String::new();
    for (offset, size) in [(0, 50), (50, 50), (100, 38)] {
        let request = json!({"fileOffset": offset, "maximumDataSize": 50});
        live.receive(&ota(BLOCK, request));
        let (name, payload) = response(&mut live);
        assert_eq!(name, "imageBlockResponse");
        assert_eq!(payload["fileOffset"], offset);
        assert_eq!(payload["dataSize"], size);
        image.push_str(&hex(&payload["data"]));
    }
    assert_eq!(image, IMAGE);
    assert!(live.published().is_empty());
    assert_eq!(live.timers().len(), 1);

    live.receive(&ota(END, json!({"status": 0})));
    let expected = json!({"manufacturerCode": 4447, "imageType": 5120, "fileVersion": 256,
        "currentTime": 0, "upgradeTime": 0});
    assert_eq!(response(&mut live), ("upgradeEndResponse".into(), expected));
    assert_eq!(live.published(), [status("success")]);
    assert!(live.timers().is_empty());
    // zigbee2mqtt's own OTA updates answer from now on
    live.receive(&ota(QUERY, json!({})));
    assert!(live.sent().is_empty());
}

/// The responses' parameters are encoded by the cluster's definition.
#[test]
fn ota_responses_are_encoded() {
    let clusters = protocol::zcl::Clusters::default();
    let encoded = |name: &str, params: Json| {
        let key = CommandKey::Name(name.into());
        let payload = CommandPayload::Params(data(params));
        let (id, bytes) = encode_response(&clusters, "genOta", 0x19, &key, &payload).unwrap();
        (id, protocol::js::buffer::hex(&bytes))
    };
    let notify = json!({"payloadType": 0, "queryJitter": 48});
    assert_eq!(encoded("imageNotify", notify), (0, "0030".into()));
    let refused = json!({"status": 150});
    assert_eq!(encoded("imageBlockResponse", refused), (5, "96".into()));
    let block = json!({"status": 0, "manufacturerCode": 4447, "imageType": 5120,
        "fileVersion": 256, "fileOffset": 50, "dataSize": 2, "data": [1, 2]});
    assert_eq!(
        encoded("imageBlockResponse", block),
        (5, "005f11001400010000320000000201 02".replace(' ', ""))
    );
}

#[test]
fn weekly_schedule_upload_fails() {
    let mut live = w600();
    let clear = |live: &mut Live| {
        let state = live.set("clear_schedule", json!("press")).unwrap();
        assert_eq!(state["schedule_upload_status"], "staged");
        live.sent();
    };
    clear(&mut live);
    let block = json!({"fileOffset": 5000, "maximumDataSize": 50});
    live.receive(&ota(BLOCK, block));
    let aborted = ("imageBlockResponse".to_string(), json!({"status": 149}));
    assert_eq!(response(&mut live), aborted);
    assert_eq!(live.published(), [status("in_progress"), status("failed")]);
    assert!(live.timers().is_empty());

    clear(&mut live);
    live.receive(&ota(END, json!({"status": 150})));
    assert!(live.sent().is_empty());
    assert_eq!(live.published(), [status("failed")]);

    live.answers.push_back(Err(Failed("no", None)));
    let error = live.set("save_schedule", json!("trigger")).unwrap_err();
    assert_eq!(error.to_string(), "no");
    assert_eq!(live.published(), [status("failed")]);

    clear(&mut live);
    let timers = live.timers();
    assert_eq!(timers, [("w600_weekly_schedule_upload", 300_000)]);
    live.fire("w600_weekly_schedule_upload");
    assert_eq!(live.published(), [status("failed")]);
    // the next report of the schedule has it too
    let state = live.receive(&report(json!({"637": 1})));
    assert_eq!(state["schedule_upload_status"], "failed");
}

#[test]
fn schedule_drafts_are_in_the_state_from_the_start() {
    let mut live = w600();
    live.state = data(json!({"weekly_schedule_sunday": "08:00/home"}));
    live.event(DeviceEvent::Start);
    assert!(live.published().is_empty(), "only cached");
    assert_eq!(live.state["weekly_schedule_sunday"], "08:00/home");
    assert_eq!(live.state["weekly_schedule_monday"], Json::Null);
    assert_eq!(live.state["schedule_upload_status"], "idle");
    let read = json!({"read": "manuSpecificLumi", "attributes": ["637"],
        "options": {"manufacturerCode": 4447}});
    assert_eq!(live.sent(), [read]);
}

/// The frames written to attribute 0xFFF2 (the time they were sent as `TTTTTTTT`, and without
/// their checksum, which covers the header alone) and the sensor selected.
fn sensor_frames(live: &mut Live) -> Vec<String> {
    (live.sent().iter())
        .map(|sent| {
            let values = &sent["attributes"];
            if let Some(source) = values["640"]["value"].as_u64() {
                return format!("source {source}");
            }
            let mut frame = hex(&values["65522"]["value"]);
            if matches!(&frame[12..14], "02" | "04") {
                let sent_at = u64::from_str_radix(&frame[18..26], 16).unwrap();
                assert!(date_now() / 1000 - sent_at < 10);
                frame.replace_range(18..26, "TTTTTTTT");
            }
            frame
        })
        .collect()
}

#[test]
fn external_temperature_is_sent_and_sent_again_when_asked_for() {
    let mut live = w600();
    let state = live.set("sensor", json!("external")).unwrap();
    assert_eq!(state, json!({"sensor": "external"}));
    let bind = [
        "aa713244125d02412fTTTTTTTT1454ef44100012345600158d00019d1b9800010055150a0100000106e6b8a9e5baa6000000000001010765",
        "aa713244135c02412fTTTTTTTT1754ef44100012345600158d00019d1b98080007fd150a0109e8aebee5a487e59ca8000000000001010365",
        "source 1",
    ];
    assert_eq!(sensor_frames(&mut live), bind);
    let state = live
        .set("external_temperature_input", json!(21.57))
        .unwrap();
    assert_eq!(state, json!({"external_temperature_input": 21.57}));
    let first = [
        "aa711344147a05411000158d00019d1b98000100554506d000",
        "aa711344157905411000158d00019d1b98080007fd00000001",
    ];
    assert_eq!(sensor_frames(&mut live), first);
    live.set("external_temperature_input", json!("-3.5"))
        .unwrap();
    let second = ["aa711344167805411000158d00019d1b9800010055c3af0000"];
    assert_eq!(sensor_frames(&mut live), second, "available already");

    let request = |marker: &str, tsn: u8| {
        let frame = format!("aa710f84074b06410c00158d00019d1b98{marker}");
        ZclMessage {
            tsn,
            ..report(json!({"65522": protocol::js::buffer::hex_decode(&frame)}))
        }
    };
    let (temperature, availability) = ("00010055", "080007fd");
    live.receive(&request(temperature, 5));
    let again = ["aa711344177705411000158d00019d1b9800010055c3af0000"];
    assert_eq!(sensor_frames(&mut live), again);
    live.receive(&request(temperature, 5));
    assert!(live.sent().is_empty(), "repeated frame");
    live.receive(&request(availability, 6));
    let available = ["aa711344187605411000158d00019d1b98080007fd00000001"];
    assert_eq!(sensor_frames(&mut live), available);
    advance_clock(60_001);
    live.receive(&request(temperature, 7));
    assert!(live.sent().is_empty(), "no longer fresh");
}

#[test]
fn external_sensor_is_bound_again() {
    let mut live = w600();
    live.dev
        .meta
        .insert("w600SensorBindingCounter".into(), json!(255));
    live.state = data(json!({"sensor": "external"}));
    // both in one command
    let message = json!({"sensor": "external", "external_temperature_input": 30});
    let state = live.set_in("sensor", message).unwrap();
    assert_eq!(
        state,
        json!({"sensor": "external", "external_temperature_input": 30})
    );
    let frames = sensor_frames(&mut live);
    assert_eq!(frames.len(), 5);
    assert!(frames[0].starts_with("aa713244ff") && frames[1].starts_with("aa71324400"));
    assert!(frames[3].ends_with("453b8000"));

    live.answers.push_back(Err(Failed("no", None)));
    assert!(live.set("sensor", json!("external")).is_err());
    assert_eq!(sensor_frames(&mut live).len(), 1);
    // not bound: a temperature binds it again
    let state = live.set("external_temperature_input", json!(20)).unwrap();
    assert_eq!(state["sensor"], "external");
    assert_eq!(sensor_frames(&mut live).len(), 5);
    live.event(DeviceEvent::Announce);
    live.set("external_temperature_input", json!(20)).unwrap();
    assert_eq!(sensor_frames(&mut live).len(), 5);

    let state = live.set("sensor", json!("internal")).unwrap();
    assert_eq!(state, json!({"sensor": "internal"}));
    let frames = sensor_frames(&mut live);
    assert_eq!(frames[0], "source 0");
    assert!(frames[1].ends_with(&format!(
        "0441{}",
        "19TTTTTTTT1454ef441000123456000000000000000000000000"
    )));
    assert!(frames[2].ends_with("1754ef441000123456000000000000000000000000"));
}

#[test]
fn turning_off_on_the_device_ends_the_schedule() {
    let mut live = w600();
    live.state = data(json!({"system_mode": "auto", "schedule": "ON"}));
    let state = live.receive(&report(json!({"625": 0})));
    assert_eq!(state["system_mode"], "off");
    assert_eq!(state["schedule"], "OFF");
    assert_eq!(state["running_state"], "idle");
    let sent = live.sent();
    assert_eq!(sent.len(), 2);
    assert_eq!(
        sent[0]["attributes"],
        json!({"637": {"value": 0, "type": 32}})
    );
    assert_eq!(sent[1]["attributes"], json!({"tempSetpointHold": 0}));
    live.receive(&report(json!({"625": 0})));
    assert!(live.sent().is_empty(), "the schedule is off");
}

/// For 15 s after a manual setpoint the preset is "none", whatever the device still reports.
#[test]
fn manual_setpoint_suppresses_the_preset() {
    let mut live = w600();
    live.state = data(json!({"system_mode": "heat", "schedule": "OFF"}));
    live.set("occupied_heating_setpoint", json!(21)).unwrap();
    assert_eq!(
        live.receive(&report(json!({"785": 2}))),
        json!({"preset": "none"})
    );
    advance_clock(15_001);
    assert_eq!(
        live.receive(&report(json!({"785": 2}))),
        json!({"preset": "away"})
    );
}

#[test]
fn heartbeat_has_the_firmware_version() {
    let mut live = w600();
    live.receive(&report(json!({"247": [0x0d, 0x23, 25, 8, 0, 0]})));
    assert_eq!(live.dev.sw_build_id.as_deref(), Some("0.0.0_0825"));
}

#[test]
fn configure_reads_what_failed_reads_do_not_stop() {
    let mut live = w600();
    live.configure().unwrap();
    let sent = live.sent();
    let reads: Vec<&Json> = (sent.iter())
        .filter(|s| s["read"] == "manuSpecificLumi")
        .map(|s| &s["attributes"])
        .collect();
    for expected in [
        json!(["625", "637", "785"]),
        json!(["640", "638"]),
        json!(["637"]),
        json!(["791"]),
    ] {
        assert!(reads.contains(&&expected), "{expected} in {reads:?}");
    }
}
