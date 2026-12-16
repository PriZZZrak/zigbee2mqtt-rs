//! CTP-R01 (Cube T1 Pro) of herdsman-converters 26.139.0: the soft switch of its operation mode
//! (`lumi_cube_operation_mode`, key 247 of `numericAttributes2Payload`) and its configure.

use serde_json::{Value as Json, json};

use super::*;
use crate::DeviceField;
use protocol::zcl::dt;

const CTP_R01: &str = "lumi.remote.cagl02";

/// A `0x00F7` struct whose element 155 (uint8) is the operation mode.
fn struct_247(mode: u8) -> Json {
    json!({"247": [0x9b, 0x20, mode]})
}

/// `/set` keeps the mode; the next report writes it instead of publishing the reported one,
/// and the mode is published once written. A failed write keeps it for the next report.
#[test]
fn ctp_r01_operation_mode_switch() {
    let reg = registry();
    let (def, dev) = lumi(&reg, CTP_R01);
    let dev = Arc::new(dev);
    let report = |data: Json| {
        let m = meta(&reg, &def, &dev, &EMPTY, &EMPTY);
        let message = msg("manuSpecificLumi", "attributeReport", data);
        let payload = reg.convert_from_zigbee(&def, &message, &m);
        (Json::Object(payload), reg.respond(&def, &message, &m))
    };
    let (p, actions) = report(struct_247(0));
    assert_eq!(p, json!({"operation_mode": "action_mode"}));
    assert!(actions.is_empty());

    let r = set_with(
        &reg,
        &def,
        &dev,
        json!({}),
        json!({"operation_mode": "scene_mode"}),
        "operation_mode",
    )
    .unwrap();
    assert!(r.actions.is_empty() && r.state.is_empty());

    let (p, actions) = report(struct_247(0));
    assert_eq!(p, json!({}));
    let [Action::Try { actions, fallback }] = &actions[..] else {
        panic!("{actions:?}")
    };
    assert!(fallback.is_empty());
    let write = ZclAction::write(
        "manuSpecificLumi",
        vec![("328".into(), Some(dt::UINT8), json!(1))],
    )
    .manufacturer(0x115f)
    .disable_default_response(true);
    assert_eq!(actions[0], Action::Zcl(write));
    // the write failed: still pending
    let (p, _) = report(struct_247(0));
    assert_eq!(p, json!({}));
    // it succeeded: published and forgotten
    let published = device_actions(&reg, &def, &dev, &EMPTY, &actions[1]);
    assert_eq!(
        published,
        [Action::PublishState(data(
            json!({"operation_mode": "scene_mode"})
        ))]
    );
    let (p, actions) = report(struct_247(1));
    assert_eq!(p, json!({"operation_mode": "scene_mode"}));
    assert!(actions.is_empty());
}

/// configure: the firmware version from the application version, the mode written and 0x148
/// read without waiting for answers.
#[test]
fn ctp_r01_configure() {
    let reg = registry();
    let (def, dev) = lumi(&reg, CTP_R01);
    let dev = DeviceRecord {
        app_version: Some(25),
        ..dev
    };
    let steps = flat_configure(&def);
    let sw = device_actions(&reg, &def, &dev, &EMPTY, &steps[0]);
    assert_eq!(
        sw,
        [Action::set_device_field(
            DeviceField::SwBuildId,
            json!("0.0.0_0025")
        )]
    );
    let options = |a: ZclAction| {
        a.endpoint(1)
            .manufacturer(0x115f)
            .disable_response(true)
            .disable_default_response(true)
    };
    let write = ZclAction::write("manuSpecificLumi", vec![("mode".into(), None, json!(1))]);
    assert_eq!(steps[1], Action::Zcl(options(write)));
    let read = ZclAction::read("manuSpecificLumi", ["328"]);
    assert_eq!(steps[2], Action::Zcl(options(read)));
}
