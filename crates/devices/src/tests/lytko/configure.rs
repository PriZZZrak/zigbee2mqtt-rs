use super::*;

/// The configure steps that run on `dev`: `bind ep cluster`, `read ep cluster attrs` (with
/// `mfr=` for a manufacturer code); `IfDevice` picks its branch.
fn configured(model: &str, dev: &DeviceRecord) -> Vec<String> {
    let reg = registry();
    let def = def_of(&reg, dev, model);
    fn walk(dev: &DeviceRecord, step: &Action, on: Option<u8>, out: &mut Vec<String>) {
        let at = |endpoint: &Option<u8>| endpoint.or(on).map_or("-".into(), |e| e.to_string());
        match step {
            Action::IfDevice {
                condition,
                actions,
                otherwise,
            } => {
                let branch = if condition.matches(dev) {
                    actions
                } else {
                    otherwise
                };
                for a in branch {
                    walk(dev, a, on, out);
                }
            }
            Action::Optional(action) => walk(dev, action, on, out),
            Action::Zcl(ZclAction::Bind {
                endpoint, cluster, ..
            }) => out.push(format!("bind {} {cluster}", at(endpoint))),
            Action::Zcl(ZclAction::Read {
                endpoint,
                cluster,
                attributes,
                manufacturer_code,
                ..
            }) => {
                let mfr = manufacturer_code.map_or(String::new(), |m| format!(" mfr={m}"));
                out.push(format!(
                    "read {} {cluster} {}{mfr}",
                    at(endpoint),
                    attributes.join(",")
                ));
            }
            _ => {}
        }
    }
    let mut out = vec![];
    for step in &def.configure {
        walk(dev, step, None, &mut out);
    }
    out
}

#[test]
fn l101ze_v2_configure_matches_the_external_converter() {
    let single = configured("L101Ze.v2", &with_endpoints("L101Ze.v2", &[1, 3]));
    assert_eq!(
        single,
        [
            "bind 1 hvacThermostat",
            "bind 1 haElectricalMeasurement",
            "bind 1 seMetering",
            "read 1 hvacThermostat localTemp,occupiedHeatingSetpoint,systemMode,runningState",
            "read 1 hvacThermostat 65280,65281,65282,65285 mfr=30583",
            "read 1 haElectricalMeasurement 1288,1295,2048",
            "read 1 seMetering currentSummDelivered",
            "bind 3 genBinaryInput",
            "read 3 genBinaryInput presentValue",
        ]
    );
    let single_no_button = configured("L101Ze.v2", &with_endpoints("L101Ze.v2", &[1]));
    assert_eq!(single_no_button.len(), 7);

    let s = configured("L101Ze.v2-S", &with_endpoints("L101Ze.v2-S", &[1, 3]));
    assert_eq!(
        s,
        [
            "bind 1 genOnOff",
            "bind 1 genBinaryInput",
            "bind 1 haElectricalMeasurement",
            "bind 1 seMetering",
            "read 1 genOnOff onOff,startUpOnOff",
            "read 1 genOnOffSwitchCfg switchType",
            "read 1 genOnOffSwitchCfg 65296 mfr=30583",
            "read 1 genBinaryInput presentValue",
            "read 1 haElectricalMeasurement 1288,1295,2048",
            "read 1 seMetering currentSummDelivered",
            "bind 3 genBinaryInput",
            "read 3 genBinaryInput presentValue",
        ]
    );

    let ts = configured("L101Ze.v2-TS", &with_endpoints("L101Ze.v2-TS", &[1, 2]));
    assert_eq!(ts.len(), 7 + 10);
    assert_eq!(ts[0], "bind 1 hvacThermostat");
    assert_eq!(ts[7], "bind 2 genOnOff");
    assert!(
        ts.iter().all(|s| !s.contains("genMultistateInput")),
        "{ts:?}"
    );
    let tt = configured("L101Ze.v2-TT", &with_endpoints("L101Ze.v2-TT", &[1, 2]));
    assert_eq!(tt.len(), 14);
    assert_eq!(tt[7], "bind 2 hvacThermostat");
    let ss = configured("L101Ze.v2-SS", &with_endpoints("L101Ze.v2-SS", &[1, 2]));
    assert_eq!(ss.len(), 20);
    assert_eq!(ss[10], "bind 2 genOnOff");
}
