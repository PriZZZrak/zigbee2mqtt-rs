//! Batch D1 (Slacky-DIY, Namron, Lytko, CTM Lyng, Eurotronic, OWON, Danfoss): what depends on the
//! device or runs outside its converters, after herdsman-converters 26.139.0. The converters
//! themselves are checked by `herdsman_fixtures::thermostats_match_herdsman`.

use serde_json::{Value as Json, json};

use super::*;

/// The configure steps that run on `dev`: `bind 2 genPowerCfg`, `report 2 cluster attribute min
/// max change`, `read 2 cluster attributes`, `write 2 cluster`; others are left out.
fn configured(model: &str, dev: &DeviceRecord) -> Vec<String> {
    let reg = registry();
    let def = def_of(&reg, dev, model);
    let mut out = vec![];
    for step in &def.configure {
        run_step(&reg, &def, dev, step, None, &mut out);
    }
    out
}

fn run_step(
    reg: &Registry,
    def: &Definition,
    dev: &DeviceRecord,
    step: &Action,
    on: Option<u8>,
    out: &mut Vec<String>,
) {
    let at = |endpoint: &Option<u8>| endpoint.or(on).map_or("-".into(), |e| e.to_string());
    let mut run = |actions: &[Action], on| {
        for a in actions {
            run_step(reg, def, dev, a, on, out);
        }
    };
    match step {
        Action::IfDevice {
            condition,
            actions,
            otherwise,
        } => run(
            if condition.matches(dev) {
                actions
            } else {
                otherwise
            },
            on,
        ),
        Action::ForEachEndpoint {
            endpoints: EndpointSelector::Ids(ids),
            actions,
        } => {
            for id in ids.iter().filter(|id| dev.ep_list.contains(id)) {
                run(actions, Some(*id));
            }
        }
        Action::Optional(action) => run(&[(**action).clone()], on),
        Action::ReadThen(_) if is_for_device(step) => {
            run(&device_actions(reg, def, dev, &EMPTY, step), on);
        }
        Action::Zcl(ZclAction::Bind {
            endpoint, cluster, ..
        }) => out.push(format!("bind {} {cluster}", at(endpoint))),
        Action::Zcl(ZclAction::Read {
            endpoint,
            cluster,
            attributes,
            ..
        }) => out.push(format!(
            "read {} {cluster} {}",
            at(endpoint),
            attributes.join(",")
        )),
        Action::Zcl(ZclAction::Write {
            endpoint,
            cluster,
            attributes,
            ..
        }) => {
            let values: Vec<String> = (attributes.iter())
                .map(|(name, _, value)| format!("{name}={value}"))
                .collect();
            out.push(format!(
                "write {} {cluster} {}",
                at(endpoint),
                values.join(",")
            ));
        }
        Action::Zcl(ZclAction::ConfigureReporting {
            endpoint, cluster, ..
        }) => out.push(format!("report {} {cluster}", at(endpoint))),
        _ => {}
    }
}

fn containing<'a>(steps: &'a [String], text: &str) -> Vec<&'a str> {
    (steps.iter().map(String::as_str))
        .filter(|s| s.contains(text))
        .collect()
}

/// `device.modelID === "PIR313" ? getEndpoint(3) : getEndpoint(2)`
#[test]
fn pir313_measures_on_the_models_endpoint() {
    for (model_id, endpoint) in [("PIR313", 3), ("PIR313-E", 2)] {
        let steps = configured("PIR313-E", &device(model_id));
        for cluster in ["msTemperatureMeasurement", "msRelativeHumidity"] {
            assert_eq!(
                containing(&steps, cluster),
                [
                    format!("bind {endpoint} {cluster}"),
                    format!("report {endpoint} {cluster}")
                ],
                "{model_id}"
            );
        }
    }
}

/// `const endpoint = device.getEndpoint(3) ?? device.getEndpoint(1)`
#[test]
fn ths317_configures_endpoint_three_when_it_exists() {
    let dev = |ids: &[(u8, &[u16], &[u16])]| with_endpoints(device("THS317-ET"), ids);
    let one = configured("THS317-ET", &dev(&[(1, &[], &[])]));
    let three = configured("THS317-ET", &dev(&[(1, &[], &[]), (3, &[], &[])]));
    assert_eq!(one[0], "bind 1 msTemperatureMeasurement");
    assert_eq!(three[0], "bind 3 msTemperatureMeasurement");
    assert_eq!(one.len(), three.len());
    assert!(three.iter().all(|s| s.contains(" 3 ")), "{three:?}");
}

/// The doorbell's IAS zone gets the coordinator as its CIE address (only with an endpoint 2).
#[test]
fn slc631_writes_the_coordinators_address() {
    let dev = |ids: &[(u8, &[u16], &[u16])]| with_endpoints(device("SLC631"), ids);
    let with = configured("SLC631", &dev(&[(1, &[], &[]), (2, &[], &[])]));
    assert_eq!(
        containing(&with, "write"),
        [r#"write 2 ssIasZone 16="0x00124b0011223344""#]
    );
    let without = configured("SLC631", &dev(&[(1, &[], &[])]));
    assert_eq!(containing(&without, "ssIasZone 16"), Vec::<&str>::new());
}

/// A room of the main controller (it has endpoint 232) reports its output, a thermostat on its
/// own gives its model.
#[test]
fn icon2_rooms_and_single_thermostats() {
    let dev = |ids: &[(u8, &[u16], &[u16])]| with_endpoints(tuya_device("0x8040", "Danfoss"), ids);
    let single = configured("Icon2", &dev(&[(1, &[], &[])]));
    assert_eq!(
        containing(&single, "genBasic"),
        ["read 1 genBasic modelId,powerSource"]
    );
    assert!(containing(&single, "danfossOutputStatus").is_empty());
    let main = configured(
        "Icon2",
        &dev(&[(1, &[], &[]), (7, &[], &[]), (232, &[], &[])]),
    );
    assert_eq!(
        containing(&main, "danfossOutputStatus"),
        [
            "read 1 hvacThermostat danfossRoomStatusCode,danfossOutputStatus",
            "read 7 hvacThermostat danfossRoomStatusCode,danfossOutputStatus",
        ]
    );
    assert_eq!(
        containing(&main, "bind 232"),
        ["bind 232 genBasic", "bind 232 haDiagnostic"]
    );
}

/// The Icon exposes the rooms its endpoints show (all 15 before the interview).
#[test]
fn icon_exposes_its_rooms() {
    let reg = registry();
    let dev = with_endpoints(
        tuya_device("0x8020", "Danfoss"),
        &[(2, &[], &[]), (5, &[], &[]), (232, &[], &[])],
    );
    let def = def_of(&reg, &dev, "Icon");
    let rooms = |dev: Option<&DeviceRecord>| {
        let exposes = serde_json::to_value(def.exposes_for(dev)).unwrap();
        (exposes.as_array().unwrap().iter())
            .filter(|e| e["name"] == "battery")
            .map(|e| e["endpoint"].as_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(rooms(Some(&dev)), ["l2", "l5"]);
    assert_eq!(rooms(None).len(), 15);
}

/// danfossExtend.danfossThermostat's setTime: `{...getTimeClusterAttributes(), timeStatus: 2}` at
/// configure, at an announce and once a day.
#[test]
fn danfoss_ally_gets_the_time() {
    let reg = registry();
    let dev = tuya_device("eTRV0100", "Danfoss");
    let def = def_of(&reg, &dev, "014G2461");
    let time = |action: &Action| {
        let mut out = vec![];
        run_step(&reg, &def, &dev, action, None, &mut out);
        out
    };
    let is_time = |steps: &[String]| {
        steps.iter().any(|s| {
            s.starts_with("write 1 genTime time=") && s.contains(",timeStatus=2,timeZone=")
        })
    };
    assert!(is_time(&configured("014G2461", &dev)));
    let [poll] = def.poll.as_slice() else {
        panic!("{} polls", def.poll.len());
    };
    let [set_time] = poll.actions.as_slice() else {
        panic!("{:?}", poll.actions);
    };
    let sent = device_actions(&reg, &def, &dev, &EMPTY, set_time);
    let [Action::WithOptions { options, action }] = sent.as_slice() else {
        panic!("{sent:?}");
    };
    assert_eq!(options.send_policy, Some(protocol::zcl::SendPolicy::Queue));
    assert!(is_time(&time(&Action::Zcl((**action).clone()))));
}

/// A `/set` of `key` in `state`.
fn set(model_id: &str, model: &str, state: Json, key: &str, value: Json) -> SetResult {
    let reg = registry();
    let dev = device(model_id);
    let def = def_of(&reg, &dev, model);
    set_with(&reg, &def, &dev, state, json!({ key: value }), key).unwrap()
}

/// Frost mode keeps the mode and setpoint it replaces in the state and restores them (herdsman
/// deletes the `_prev_*` keys from the state, here they become `null`).
#[test]
fn namron_frost_mode_restores_the_state() {
    let written = |r: &SetResult| match r.actions.as_slice() {
        [Action::Zcl(ZclAction::Write { attributes, .. })] => attributes
            .iter()
            .map(|(_, _, v)| v.as_f64().unwrap())
            .collect::<Vec<_>>(),
        other => panic!("not one write: {other:?}"),
    };
    let heating = json!({"system_mode": "auto", "occupied_heating_setpoint": 22.5});
    let on = set(
        "Panel Heater",
        "4512776/4512777",
        heating,
        "frost_mode",
        json!("ON"),
    );
    assert_eq!(written(&on), [4.0, 700.0]);
    assert_eq!(
        Json::Object(on.state),
        json!({"frost_mode": true, "_prev_system_mode": "auto", "_prev_occupied_heating_setpoint": 22.5})
    );
    let frost = json!({"frost_mode": true, "_prev_system_mode": "auto", "_prev_occupied_heating_setpoint": 22.5});
    let off = set(
        "Panel Heater",
        "4512776/4512777",
        frost,
        "frost_mode",
        json!("OFF"),
    );
    assert_eq!(written(&off), [1.0, 2250.0]);
    assert_eq!(
        Json::Object(off.state),
        json!({"frost_mode": false, "_prev_system_mode": null, "_prev_occupied_heating_setpoint": null})
    );
}

/// The 4512795 asks for the time by reporting 0x800a = 1: local time (Unix epoch) to 0x800b, then
/// 0x800a is cleared.
#[test]
fn namron_4512795_asks_for_the_time() {
    let reg = registry();
    let dev = device("4512795");
    let def = def_of(&reg, &dev, "4512795");
    let dev = Arc::new(dev);
    let meta = Meta::new(&def, &dev, reg.store(), &EMPTY, &EMPTY);
    let answer = |data: Json| {
        let m = msg("hvacThermostat", "attributeReport", data);
        reg.respond(&def, &m, &meta)
    };
    assert!(answer(json!({"32778": 0})).is_empty());
    let text = format!("{:?}", answer(json!({"32778": 1})));
    let (time, flag) = (text.find("32779"), text.find("32778"));
    assert!(time.is_some() && time < flag, "{text}");
}

/// `{disableDefaultResponse: false}`: the knob wants a default response to its writes.
#[test]
fn namron_4566700_asks_for_default_responses() {
    let r = set(
        "4566700",
        "4566700",
        json!({}),
        "start_brightness",
        json!(5),
    );
    let [Action::WithOptions { options, .. }] = r.actions.as_slice() else {
        panic!("without options: {:?}", r.actions);
    };
    assert!(options.default_response);
}

/// herdsman only changes the cached state (`meta.state.x = ..`); here it is published.
#[test]
fn ac221_pairing_codes() {
    let code = set("AC221", "AC221", json!({}), "pairing_code", json!(" 123 "));
    assert_eq!(command_wire("AC221", &code), (32, vec![123, 0]));
    assert_eq!(Json::Object(code.state), json!({"pairing_code": " 123 "}));
    let start = set(
        "AC221",
        "AC221",
        json!({}),
        "one_key_pairing",
        json!("start"),
    );
    assert_eq!(command_wire("AC221", &start), (82, vec![1]));
    assert_eq!(
        Json::Object(start.state),
        json!({"one_key_pairing_status": null, "one_key_pairing_result": null})
    );
}

fn command_wire(model_id: &str, r: &SetResult) -> (u8, Vec<u8>) {
    let reg = registry();
    let def = def_of(&reg, &device(model_id), model_id);
    let (_, id, payload) = command_in(&def, &r.actions[0]);
    (id, payload.to_vec())
}
