//! Bosch (lib/bosch.ts). The converters are checked against herdsman's in
//! [`herdsman_fixtures`](super::herdsman_fixtures); here is what that fixture can't hold: exposes
//! that follow cached attributes and Home Assistant discovery payloads
//! (`fixtures/bosch_devices.json`: herdsman's own), configure, start hooks, timers and requests
//! that wait for an answer.

use serde_json::{Value as Json, json};

use super::*;
use crate::{CommandPayload, DeviceEvent};
use protocol::js;

const OPTIONS_CLUSTER: &str = "boschEnergyDevice";

fn recorded(part: &str) -> Vec<Json> {
    let fixture: Json = serde_json::from_str(include_str!("fixtures/bosch_devices.json")).unwrap();
    fixture[part].as_array().unwrap().clone()
}

/// The requests of `actions` with their endpoints, as `<endpoint> <what> <cluster> <details>`.
fn steps(actions: &[Action]) -> Vec<String> {
    fn step(a: &Action, out: &mut Vec<String>) {
        let ep = |e: &Option<u8>| e.map_or("-".to_string(), |e| e.to_string());
        out.push(match a {
            Action::Zcl(ZclAction::Read {
                endpoint,
                cluster,
                attributes,
                ..
            }) => format!("{} read {cluster} {}", ep(endpoint), attributes.join(",")),
            Action::Zcl(ZclAction::Write {
                endpoint,
                cluster,
                attributes,
                ..
            }) => {
                let values: Vec<String> = (attributes.iter())
                    .map(|(name, _, value)| format!("{name}={value}"))
                    .collect();
                format!("{} write {cluster} {}", ep(endpoint), values.join(","))
            }
            Action::Zcl(ZclAction::Bind {
                endpoint, cluster, ..
            }) => format!("{} bind {cluster}", ep(endpoint)),
            Action::Zcl(ZclAction::ConfigureReporting {
                endpoint,
                cluster,
                items,
                ..
            }) => {
                let items: Vec<String> = (items.iter())
                    .map(|i| format!("{}:{}-{}", i.attribute, i.min, i.max))
                    .collect();
                format!("{} report {cluster} {}", ep(endpoint), items.join(","))
            }
            Action::Zcl(ZclAction::Command(c)) => {
                let (id, payload) = wire(c);
                format!(
                    "{} command {} {id:#04x} {payload:?}",
                    ep(&c.endpoint),
                    c.cluster
                )
            }
            Action::WithOptions { action, .. } => {
                return step(&Action::Zcl((**action).clone()), out);
            }
            Action::Optional(action) => return step(action, out),
            Action::Try { actions, .. } | Action::ForEachEndpoint { actions, .. } => {
                return actions.iter().for_each(|a| step(a, out));
            }
            other => format!("{other:?}"),
        });
    }
    let mut out = vec![];
    actions.iter().for_each(|a| step(a, &mut out));
    out
}

fn start_actions(reg: &Registry, def: &Definition, dev: &DeviceRecord) -> Vec<Action> {
    let dev = Arc::new(dev.test_copy());
    let meta = Meta::new(def, &dev, reg.store(), &EMPTY, &EMPTY);
    reg.event_actions(def, DeviceEvent::Start, &meta)
}

fn respond(
    reg: &Registry,
    def: &Definition,
    dev: &DeviceRecord,
    state: Json,
    m: &ZclMessage,
) -> Vec<Action> {
    let (dev, state) = (Arc::new(dev.test_copy()), data(state));
    reg.respond(def, m, &Meta::new(def, &dev, reg.store(), &EMPTY, &state))
}

#[test]
fn exposes_follow_the_cached_attributes() {
    let reg = registry();
    for case in recorded("exposes") {
        let model = case["model"].as_str().unwrap();
        let dev = cached(
            device(case["model_id"].as_str().unwrap()),
            OPTIONS_CLUSTER,
            case["cached"].clone(),
        );
        let inputs: Vec<u16> = serde_json::from_value(case["inputs"].clone()).unwrap();
        let mut dev = dev;
        dev.endpoint_mut(1).in_cluster_list = inputs;
        let def = def_of(&reg, &dev, model);
        let exposes = serde_json::to_value(def.exposes_for(Some(&dev))).unwrap();
        let names = |e: &Json| names(e).join(" ");
        let expected = &case["expected"];
        // the `linkquality` zigbee2mqtt adds isn't in either
        assert_eq!(
            names(&exposes),
            names(expected),
            "{model} {}",
            case["cached"]
        );
        let (got, want) = (exposes.as_array().unwrap(), expected.as_array().unwrap());
        for (got, want) in got.iter().zip(want) {
            let numbers =
                |v: &Json| serde_json::from_str::<Json>(&js::stable_stringify(v)).unwrap();
            assert_eq!(numbers(got), numbers(want), "{model} {}", case["cached"]);
        }
    }
}

#[test]
fn home_assistant_discovery_matches_herdsman() {
    let reg = registry();
    for case in recorded("discovery") {
        let model = case["model"].as_str().unwrap();
        let dev = device(match model {
            "BTH-RA" => "RBSH-TRV0-ZB-EU",
            "BTH-RM" => "RBSH-RTH0-BAT-ZB-EU",
            "BTH-RM230Z" => "RBSH-RTH0-ZB-EU",
            "BSD-2" => "RBSH-SD-ZB-EU",
            other => panic!("{other}"),
        });
        let def = def_of(&reg, &dev, model);
        let mut payload = data(case["payload"].clone());
        reg.override_ha_discovery(&def, &mut payload, &data(case["options"].clone()))
            .unwrap();
        assert_eq!(Json::Object(payload), case["expected"], "{model}");
    }
}

#[test]
fn a_renamed_cluster_is_read_once() {
    let reg = registry();
    let dev = cached(device("RBSH-SWD-ZB"), "genBasic", json!({}));
    let def = def_of(&reg, &dev, "BSEN-C2");
    let hook = start_actions(&reg, &def, &dev);
    let run = |dev: &DeviceRecord| device_actions(&reg, &def, dev, &EMPTY, &hook[0]);
    // nothing of the cluster in the database: only marked
    let actions = run(&dev);
    assert!(matches!(actions[0], Action::ExposesChanged), "{actions:?}");
    assert_eq!(actions.len(), 2);

    // the attributes that aren't cached, each on its own
    let dev = cached(
        device("RBSH-SWD-ZB"),
        "boschDoorWindowContactCluster",
        json!({"breakFunctionEnabled": 1, "breakFunctionState": 0, "unknownFour": 1,
               "unknownThree": 1, "unknownTwo": 1, "unknownOne": 1}),
    );
    let reads: Vec<String> = steps(&run(&dev)[..3]);
    assert_eq!(
        reads,
        [
            "1 read boschDoorWindowContactCluster breakFunctionTimeout",
            "1 read boschDoorWindowContactCluster vibrationDetectionEnabled",
            "1 read boschDoorWindowContactCluster vibrationDetectionSensitivity",
        ]
    );

    let mut done = dev.test_copy();
    done.meta
        .insert("renamedClusters".into(), json!(["boschSpecific"]));
    assert!(run(&done).is_empty());
}

#[test]
fn bsen_cv_lowers_the_default_sensitivity_once() {
    let reg = registry();
    let mut dev = device("RBSH-SWDV-ZB");
    let def = def_of(&reg, &dev, "BSEN-CV");
    let step = (def.configure.iter())
        .find(|a| is_for_device(a))
        .expect("a computed step");
    let first = device_actions(&reg, &def, &dev, &EMPTY, step);
    assert_eq!(
        steps(&first[..1]),
        ["1 write boschDoorWindowContactCluster vibrationDetectionSensitivity=3"]
    );
    dev.meta
        .insert("newDefaultSensitivityApplied".into(), json!(true));
    assert!(device_actions(&reg, &def, &dev, &EMPTY, step).is_empty());
    // the break timeout 0xff is "no limit"
    let m = msg(
        "boschDoorWindowContactCluster",
        "readResponse",
        json!({"breakFunctionTimeout": 255}),
    );
    assert_eq!(
        convert(&reg, &def, &dev, m),
        json!({"break_function_timeout": null})
    );
}

/// `occupancy` is held for 184 s after a detection, over a restart too.
#[test]
fn bsen_m_holds_the_occupancy() {
    let reg = registry();
    let mut dev = device("RFPR-ZB-SH-EU");
    let def = def_of(&reg, &dev, "BSEN-M");
    let alarm = msg(
        "ssIasZone",
        "commandStatusChangeNotification",
        json!({"zonestatus": 1, "extendedstatus": 0}),
    );
    let actions = respond(&reg, &def, &dev, json!({}), &alarm);
    let [lock, Action::Timer { ms, action, .. }] = &actions[..] else {
        panic!("{actions:?}");
    };
    assert_eq!(*ms, 184_000);
    assert!(
        matches!(&**action, Action::PublishState(p) if p["occupancy"] == json!(false)),
        "{action:?}"
    );
    assert!(format!("{lock:?}").contains("occupancyLockTimeout"));
    assert!(start_actions(&reg, &def, &dev).is_empty());

    // locked: nothing more, the state is read when the lock ends
    let now = std::time::UNIX_EPOCH.elapsed().unwrap().as_millis();
    let far = u64::try_from(now).unwrap() + 100_000;
    dev.meta.insert("occupancyLockTimeout".into(), json!(far));
    assert!(respond(&reg, &def, &dev, json!({}), &alarm).is_empty());
    let start = start_actions(&reg, &def, &dev);
    let [Action::Timer { ms, action, .. }] = &start[..] else {
        panic!("{start:?}");
    };
    assert!((90_000..=100_000).contains(ms), "{ms}");
    assert_eq!(
        steps(std::slice::from_ref(&**action)),
        ["1 read ssIasZone zoneStatus"]
    );
    // ended while the server was down: read now
    dev.meta.insert("occupancyLockTimeout".into(), json!(1000));
    let start = start_actions(&reg, &def, &dev);
    assert_eq!(steps(&start), ["1 read ssIasZone zoneStatus"]);
}

#[test]
fn bsir_ez_acknowledges_tamper_and_power_outage_once() {
    let reg = registry();
    let dev = device("RBSH-OS-ZB-EU");
    let def = def_of(&reg, &dev, "BSIR-EZ");
    let m = cmd(
        "ssIasZone",
        "commandStatusChangeNotification",
        1,
        7,
        json!({"zonestatus": 6, "extendedstatus": 0}),
    );
    assert_eq!(
        convert(&reg, &def, &dev, m.clone()),
        json!({"external_trigger": false, "tamper": true, "power_outage": "outage_detected"})
    );
    let actions = respond(&reg, &def, &dev, json!({}), &m);
    let data: Vec<String> = (actions.iter())
        .map(|a| {
            let Action::Optional(a) = a else {
                panic!("{a:?}")
            };
            let a = format!("{a:?}");
            assert!(
                a.contains("acknowledgeStatusChange") && a.contains("4617"),
                "{a}"
            );
            a
        })
        .collect();
    assert_eq!(data.len(), 2);
    assert!(
        data[0].contains("Number(2)") && data[1].contains("Number(4)"),
        "{data:?}"
    );
    // the same transaction again
    assert_eq!(convert(&reg, &def, &dev, m.clone()), json!({}));
    assert!(respond(&reg, &def, &dev, json!({}), &m).is_empty());
}

/// What `alarm_control` sends, the broadcasts as `(address, endpoint, alarmMode, alarmTimeout)`.
fn alarm(actions: &[Action]) -> Vec<String> {
    (actions.iter())
        .map(|a| match a {
            Action::WithOptions { action, .. } => match &**action {
                ZclAction::Broadcast {
                    command,
                    address,
                    endpoint,
                } => {
                    let CommandPayload::Params(p) = &command.payload else {
                        panic!("{command:?}");
                    };
                    assert_eq!(command.manufacturer_code, Some(0x1209));
                    format!(
                        "broadcast {address:#x}/{endpoint} {} {}",
                        p["alarmMode"], p["alarmTimeout"]
                    )
                }
                ZclAction::Command(_) => "unicast".into(),
                other => panic!("{other:?}"),
            },
            Action::Wait { ms } => format!("wait {ms}"),
            Action::CancelTimersOfAll { .. } => "cancel".into(),
            Action::Timer { ms, action, .. } => match &**action {
                Action::Try { actions, .. } => format!("in {ms}: {}", alarm(actions).join(", ")),
                other => panic!("{other:?}"),
            },
            Action::PublishState(p) => format!("publish {}", Json::Object(p.clone())),
            other => panic!("{other:?}"),
        })
        .collect()
}

#[test]
fn bsd_2_broadcasts_its_alarm_and_prolongs_it() {
    let reg = registry();
    let dev = device("RBSH-SD-ZB-EU");
    let def = def_of(&reg, &dev, "BSD-2");
    let set = |state: Json, value: &str| {
        let message = json!({"alarm_control": value});
        set_with(&reg, &def, &dev, state, message, "alarm_control")
    };
    let burglar = [
        "broadcast 0xffff/255 1 240",
        "wait 4000",
        "broadcast 0xffff/255 1 240",
        "wait 4000",
    ];
    // without a state for it the default (broadcast) is published
    let r = set(json!({}), "burglar").unwrap();
    assert_eq!(r.state, data(json!({"alarm_control": "burglar"})));
    let mut expected = vec![
        r#"publish {"broadcast_alarms":"ON"}"#.to_string(),
        "cancel".into(),
    ];
    expected.extend(burglar.map(Into::into));
    expected.push(format!("in 180000: {}", burglar.join(", ")));
    assert_eq!(alarm(&r.actions), expected);

    // off: the active alarm, or both
    let off = |state: Json| alarm(&set(state, "off").unwrap().actions);
    assert_eq!(
        off(json!({"broadcast_alarms": "ON", "alarm_control": "smoke"})),
        [
            "cancel",
            "broadcast 0xffff/255 0 0",
            "wait 4000",
            "broadcast 0xffff/255 0 0",
            "wait 4000"
        ]
    );
    assert_eq!(
        off(json!({"broadcast_alarms": "OFF"})),
        ["cancel", "unicast", "unicast"]
    );
    let e = set(json!({}), "fire").unwrap_err().to_string();
    assert!(
        e.contains("'fire' not allowed, choose between: off,smoke,burglar"),
        "{e}"
    );
    // the level is enforced once
    let start = start_actions(&reg, &def, &dev);
    assert_eq!(
        steps(&start)[0],
        "1 write ssIasZone currentZoneSensitivityLevel=0"
    );
    let mut done = dev.test_copy();
    done.meta
        .insert("enforceDefaultSensitivityLevelApplied".into(), json!(true));
    assert!(start_actions(&reg, &def, &done).is_empty());
}

#[test]
fn bmct_dz_checks_a_limit_against_the_other_one() {
    let reg = registry();
    let dev = device("RBSH-MMD-ZB-EU");
    let def = def_of(&reg, &dev, "BMCT-DZ");
    let run = |key: &str, value: i64, read: Json| {
        let r = set_with(&reg, &def, &dev, json!({}), json!({ key: value }), key).unwrap();
        continue_with(&reg, &def, &dev, json!({}), &r.actions[0], read)
    };
    let r = run("minimum_brightness", 20, json!({"maximumBrightness": 200})).unwrap();
    assert_eq!(
        steps(&r.actions),
        ["- write boschEnergyDevice minimumBrightness=20"]
    );
    assert_eq!(r.state, data(json!({"minimum_brightness": 20})));
    let e = run("minimum_brightness", 200, json!({"maximumBrightness": 200})).unwrap_err();
    assert!(
        (e.to_string())
            .contains("The minimum brightness must be lower than the maximum brightness!")
    );
    let e = run("maximum_brightness", 5, json!({"minimumBrightness": 5})).unwrap_err();
    assert!(
        (e.to_string())
            .contains("The maximum brightness must be higher than the minimum brightness!")
    );
}

/// The exposes of the relay change when the pulsed mode starts or ends.
#[test]
fn bmct_rz_follows_the_pulse_length() {
    let reg = registry();
    let mut dev = device("RBSH-MMR-ZB-EU");
    let def = def_of(&reg, &dev, "BMCT-RZ");
    let report = |v: u64| {
        msg(
            OPTIONS_CLUSTER,
            "attributeReport",
            json!({"pulseLength": v}),
        )
    };
    let changes = |dev: &DeviceRecord, v| respond(&reg, &def, dev, json!({}), &report(v)).len();
    assert_eq!((changes(&dev, 10), changes(&dev, 0)), (2, 0));
    dev.meta.insert("pulseLength".into(), json!(1));
    assert_eq!((changes(&dev, 15), changes(&dev, 0)), (0, 2));
}

#[test]
fn bmct_slz_configure_and_state_by_endpoint() {
    let reg = registry();
    let dev = with_endpoints(
        device("RBSH-MMS-ZB-EU"),
        &[
            (1, &[0xfca0], &[]),
            (2, &[6, 0xfca0], &[]),
            (3, &[6, 0xfca0], &[]),
        ],
    );
    let def = def_of(&reg, &dev, "BMCT-SLZ");
    let all = steps(&def.configure);
    // the definition's own steps, before those of the extends
    let own = all
        .iter()
        .position(|s| s == "1 read boschEnergyDevice deviceMode")
        .unwrap();
    let output = |ep: u8| {
        [
            format!("{ep} bind genIdentify"),
            format!("{ep} bind genOnOff"),
            format!("{ep} bind boschEnergyDevice"),
            format!("{ep} report genOnOff onOff:0-3600"),
            format!("{ep} read genOnOff onOff,startUpOnOff"),
            format!("{ep} read boschEnergyDevice switchMode,childLock,autoOffEnabled,autoOffTime"),
        ]
    };
    let mut expected: Vec<String> = vec![
        "1 read boschEnergyDevice deviceMode".into(),
        "1 bind genIdentify".into(),
        "1 read boschEnergyDevice switchType".into(),
    ];
    expected.extend(output(2));
    expected.extend(output(3));
    expected.extend(
        [
            "1 bind genIdentify",
            "1 bind closuresWindowCovering",
            "1 bind boschEnergyDevice",
            "1 report closuresWindowCovering currentPositionLiftPercentage:1-65000",
            "1 read closuresWindowCovering currentPositionLiftPercentage",
            "1 report boschEnergyDevice motorState:0-65000",
            "1 read boschEnergyDevice switchType,switchMode,motorState,calibrationOpeningTime,\
             calibrationClosingTime,calibrationButtonHoldTime,calibrationMotorStartDelay,childLock",
        ]
        .map(String::from),
    );
    assert_eq!(all[own..own + expected.len()], expected);

    // the defaults of a new switch type go to the module and both outputs
    let r = set_with(
        &reg,
        &def,
        &dev,
        json!({}),
        json!({"switch_type": "button"}),
        "switch_type",
    )
    .unwrap();
    let endpoints: Vec<String> = (steps(&r.actions).iter())
        .filter(|s| s.contains("write"))
        .map(|s| s[..1].to_string())
        .collect();
    assert_eq!(endpoints, ["-", "-", "2", "3"]);
}

/// A relay without the thermostat's `genOnOff` has no reporting to configure.
#[test]
fn bth_rm230z_relay_only_with_its_cluster() {
    let reg = registry();
    let dev = with_endpoints(device("RBSH-RTH0-ZB-EU"), &[(1, &[0x0201], &[])]);
    let def = def_of(&reg, &dev, "BTH-RM230Z");
    let step = def.configure.iter().find(|a| is_for_device(a)).unwrap();
    assert!(device_actions(&reg, &def, &dev, &EMPTY, step).is_empty());
    let dev = with_endpoints(dev, &[(1, &[0x0201], &[]), (2, &[6], &[])]);
    assert_eq!(
        steps(&device_actions(&reg, &def, &dev, &EMPTY, step)),
        ["2 bind genOnOff", "2 report genOnOff onOff:0-65000"]
    );
}

/// A requested valve adaptation starts with the status the state had before the message.
#[test]
fn bth_ra_starts_a_requested_valve_adaptation() {
    let reg = registry();
    let dev = device("RBSH-TRV0-ZB-EU");
    let def = def_of(&reg, &dev, "BTH-RA");
    let ready = msg(
        "hvacThermostat",
        "attributeReport",
        json!({"valveAdaptStatus": 1}),
    );
    let sent = |state: Json| respond(&reg, &def, &dev, state, &ready).len();
    assert_eq!(
        sent(json!({"automatic_valve_adapt": true, "valve_adapt_status": "ready_to_calibrate"})),
        1
    );
    assert_eq!(
        sent(json!({"automatic_valve_adapt": true, "valve_adapt_status": "none"})),
        0
    );
    assert_eq!(
        sent(json!({"automatic_valve_adapt": false, "valve_adapt_status": "error"})),
        0
    );
}

/// The steps of a weekly schedule write as the thermostat answers them.
mod weekly_schedule {
    use super::*;

    struct Trv {
        reg: Registry,
        dev: DeviceRecord,
        def: Arc<Definition>,
    }

    fn trv() -> Trv {
        let reg = registry();
        let dev = device("RBSH-TRV0-ZB-EU");
        let def = def_of(&reg, &dev, "BTH-RA");
        Trv { reg, dev, def }
    }

    fn schedule(heat: u64) -> Json {
        json!({"numoftrans": 1, "dayofweek": 2, "mode": 1,
               "transitions": [{"transitionTime": 360, "heatSetpoint": heat}]})
    }

    impl Trv {
        /// The queued steps of setting Monday.
        fn set(&self, value: &str) -> anyhow::Result<Action> {
            let key = "weekly_schedule_monday";
            let message = json!({ key: value });
            let r = set_with(&self.reg, &self.def, &self.dev, json!({}), message, key)?;
            assert!(r.state.is_empty(), "published from the read-back");
            match &r.actions[..] {
                [Action::Serialized { actions, .. }] => Ok(actions[0].clone()),
                other => panic!("{other:?}"),
            }
        }

        /// The request waiting first in `queued`, if it is still the newest.
        fn first(&self, queued: &Action) -> Option<Action> {
            let actions = device_actions(&self.reg, &self.def, &self.dev, &EMPTY, queued);
            actions.into_iter().next()
        }

        fn answer(
            &self,
            request: &Action,
            values: Json,
            situation: Situation,
        ) -> anyhow::Result<Vec<Action>> {
            let values = data(values);
            let (reg, def, dev) = (&self.reg, &self.def, &self.dev);
            resume_in(reg, def, dev, &EMPTY, request, &values, situation).map(|r| r.actions)
        }
    }

    const OK: Situation = Situation {
        group: None,
        error: None,
        status: None,
    };
    const TIMEOUT: Situation = Situation {
        group: None,
        error: Some("timeout"),
        status: None,
    };

    fn refused(status: u8) -> Situation<'static> {
        Situation {
            status: Some(status),
            error: Some("Status 'FAILURE'"),
            group: None,
        }
    }

    #[test]
    fn a_write_is_read_back() {
        let t = trv();
        let write = t.first(&t.set("06:00/21").unwrap()).unwrap();
        let read = t.answer(&write, json!({}), OK).unwrap();
        assert!(t.answer(&read[0], schedule(2100), OK).unwrap().is_empty());
        // another schedule: written once more, then an error
        let again = t.answer(&read[0], schedule(1700), OK).unwrap();
        let read = t.answer(&again[0], json!({}), TIMEOUT).unwrap();
        assert!(matches!(read[0], Action::Wait { ms: 2000 }), "{read:?}");
        let e = t.answer(&read[1], schedule(1700), OK).unwrap_err();
        assert_eq!(
            e.to_string(),
            "Monday: weekly schedule not stored after two attempts (first: acknowledged, second: \
             timeout), the thermostat reports '06:00/17' instead of '06:00/21'!"
        );
    }

    #[test]
    fn errors_of_the_thermostat() {
        let t = trv();
        let write = t.first(&t.set("06:00/21").unwrap()).unwrap();
        let e = t.answer(&write, json!({}), refused(0x87)).unwrap_err();
        assert_eq!(
            e.to_string(),
            "Monday: the thermostat refused the weekly schedule (INVALID_VALUE)!"
        );
        // three attempts to read it back, 2 s apart
        let mut read = t.answer(&write, json!({}), TIMEOUT).unwrap();
        for _ in 0..2 {
            read = t.answer(&read[1], json!({}), TIMEOUT).unwrap();
            assert!(matches!(read[0], Action::Wait { ms: 2000 }), "{read:?}");
        }
        let e = t.answer(&read[1], json!({}), OK).unwrap_err();
        assert_eq!(
            e.to_string(),
            "Monday: no weekly schedule received after 3 attempts (no weekly schedule for this day \
             in the response), the write was not confirmed either (timeout)!"
        );
    }

    #[test]
    fn only_the_newest_value_is_sent() {
        let t = trv();
        let (old, new) = (t.set("06:00/21").unwrap(), t.set("07:00/20").unwrap());
        assert!(t.first(&old).is_none());
        assert!(t.first(&new).is_some());
        assert!(t.set("nonsense").is_err());
        assert!(t.first(&new).is_some(), "an invalid value replaces nothing");
    }

    #[test]
    fn a_response_is_published() {
        let t = trv();
        let mut rsp = schedule(2150);
        rsp["transitions"]
            .as_array_mut()
            .unwrap()
            .insert(0, json!({"transitionTime": 1350, "heatSetpoint": 1700}));
        let m = msg("hvacThermostat", "commandGetWeeklyScheduleRsp", rsp);
        assert_eq!(
            convert(&t.reg, &t.def, &t.dev, m),
            json!({"weekly_schedule_monday": "06:00/21.5 22:30/17"})
        );
    }
}
