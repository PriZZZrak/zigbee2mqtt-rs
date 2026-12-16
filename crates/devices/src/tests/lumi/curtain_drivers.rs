//! The Aqara curtain drivers of herdsman-converters 26.139.0 (lib/lumi.ts): ZNCLBL01LM (Curtain
//! driver E1, `numericAttributes2Payload` keys 107 / 1035 - 1065 with its terminal position
//! bookkeeping), ZNJLBL01LM (Roller shade driver E1, 1032 - 1034) and the C3 calibration
//! (`lumi_curtain_limits_calibration`, `lumi_curtain_automatic_calibration_ZNCLDJ01LM`).

use serde_json::{Value as Json, json};

use super::*;
use crate::DeviceField;
use protocol::zcl::dt;
use protocol::zcl::specific::closures_window_covering::GoToLiftPercentage;

const ZNCLBL01LM: &str = "lumi.curtain.acn003";
const ZNJLBL01LM: &str = "lumi.curtain.acn002";
const ZNCLDJ01LM: &str = "lumi.curtain.acn04";

/// A driver: what a message publishes and the responders send, what a `/set` sends.
struct Driver {
    reg: Registry,
    def: Arc<Definition>,
    dev: Arc<DeviceRecord>,
}

impl Driver {
    fn new(model_id: &str) -> Self {
        let reg = registry();
        let (def, dev) = lumi(&reg, model_id);
        Self {
            reg,
            def,
            dev: Arc::new(dev),
        }
    }

    fn receive_with(&self, options: Json, cluster: &str, data: Json) -> (Json, Vec<Action>) {
        let options = super::data(options);
        let m = meta(&self.reg, &self.def, &self.dev, &options, &EMPTY);
        let message = msg(cluster, "attributeReport", data);
        let payload = self.reg.convert_from_zigbee(&self.def, &message, &m);
        let actions = self.reg.respond(&self.def, &message, &m);
        (Json::Object(payload), actions)
    }

    fn lumi(&self, data: Json) -> (Json, Vec<Action>) {
        self.receive_with(json!({}), "manuSpecificLumi", data)
    }

    fn lift(&self, value: u64) -> Json {
        let data = json!({"currentPositionLiftPercentage": value});
        self.receive_with(json!({}), "closuresWindowCovering", data)
            .0
    }

    fn set(&self, key: &str, value: Json) -> anyhow::Result<SetResult> {
        set_with(
            &self.reg,
            &self.def,
            &self.dev,
            json!({}),
            json!({ key: value }),
            key,
        )
    }
}

fn read_lift() -> Action {
    let read =
        ZclAction::read("closuresWindowCovering", ["currentPositionLiftPercentage"]).endpoint(1);
    Action::Optional(Box::new(Action::Zcl(read)))
}

/// 1057 is the motor; 107 the position, left out while the motor stops or stands still; once
/// the motor stops the position is read, once.
#[test]
fn znclbl01lm_motor_and_position() {
    let d = Driver::new(ZNCLBL01LM);
    let (p, actions) = d.lumi(json!({"1057": 1}));
    assert_eq!(p, json!({"motor_state": "opening", "running": true}));
    assert!(actions.is_empty());
    assert_eq!(
        d.lumi(json!({"107": 50})).0,
        json!({"position": 50, "state": "OPEN"})
    );
    // the stop: 107 of the same report is stale
    let (p, actions) = d.lumi(json!({"107": 48, "1057": 2}));
    assert_eq!(p, json!({"motor_state": "stopped", "running": false}));
    assert_eq!(actions, [read_lift()]);
    // stopped already: no read, no position
    let (p, actions) = d.lumi(json!({"1057": 2}));
    assert_eq!(p, json!({"motor_state": "stopped", "running": false}));
    assert!(actions.is_empty());
    assert_eq!(d.lumi(json!({"107": 40})).0, json!({}));
    // moving again (closing, inverted: opening)
    let (p, _) = d.receive_with(
        json!({"invert_cover": true}),
        "manuSpecificLumi",
        json!({"1057": 0}),
    );
    assert_eq!(p, json!({"motor_state": "opening", "running": true}));
    let (p, _) = d.receive_with(
        json!({"invert_cover": true}),
        "manuSpecificLumi",
        json!({"107": 30}),
    );
    assert_eq!(p, json!({"position": 70, "state": "CLOSE"}));
}

/// Sent to an end, a stopped driver's 98 - 99 % (1 - 2 %) is that end; a position between, or
/// one while moving, as reported.
#[test]
fn znclbl01lm_terminal_position() {
    let d = Driver::new(ZNCLBL01LM);
    let r = d.set("position", json!(100)).unwrap();
    let go = ZclAction::cluster_command(&GoToLiftPercentage {
        percentageliftvalue: 100,
    });
    assert_eq!(r.actions, [Action::Zcl(go)]);
    assert_eq!(r.state, data(json!({"position": 100})));
    // moving: as reported
    d.lumi(json!({"1057": 1}));
    assert_eq!(d.lift(98), json!({"position": 98, "state": "OPEN"}));
    d.lumi(json!({"1057": 2}));
    assert_eq!(d.lift(99), json!({"position": 100, "state": "OPEN"}));
    assert_eq!(d.lift(97), json!({"position": 97, "state": "OPEN"}));
    // reported at 0: 1 - 2 % is closed until the motor runs again
    assert_eq!(d.lift(0), json!({"position": 0, "state": "CLOSE"}));
    assert_eq!(d.lift(2), json!({"position": 0, "state": "CLOSE"}));
    assert_eq!(d.lift(3), json!({"position": 3, "state": "OPEN"}));
    // a target between the ends forgets them
    d.set("position", json!(50)).unwrap();
    assert_eq!(d.lift(2), json!({"position": 2, "state": "OPEN"}));
    // the target the device reports (1055) counts too
    assert_eq!(d.lumi(json!({"1055": 0})).0, json!({"target_position": 0}));
    assert_eq!(d.lift(1), json!({"position": 0, "state": "CLOSE"}));
    // get reads the window covering lift
    let m = Meta::new(&d.def, &d.dev, d.reg.store(), &EMPTY, &EMPTY).for_set(&EMPTY);
    assert_eq!(
        d.reg.convert_get(&d.def, "position", &m).unwrap(),
        [native_read(
            "closuresWindowCovering",
            &["currentPositionLiftPercentage"]
        )]
    );
}

/// The other keys of ZNCLBL01LM, and its firmware version (238) replacing genBasic's.
#[test]
fn znclbl01lm_attributes() {
    let d = Driver::new(ZNCLBL01LM);
    assert_eq!(
        d.lumi(json!({"1064": 2})).0,
        json!({"hooks_state": "locking", "hooks_lock": "UNLOCK"})
    );
    assert_eq!(d.lumi(json!({"1065": 10})).0, json!({"illuminance": 500}));
    assert_eq!(d.lumi(json!({"1035": 7800})).0, json!({"voltage": 7800}));
    assert_eq!(
        d.lumi(json!({"1061": 1})).0,
        json!({"action": "manual_open"})
    );
    let (p, _) = d.receive_with(
        json!({"invert_cover": true}),
        "manuSpecificLumi",
        json!({"1061": 1}),
    );
    assert_eq!(p, json!({"action": "manual_close"}));
    // a value the lookup doesn't know fails the conversion
    assert_eq!(d.lumi(json!({"1063": 5, "1065": 1})).0, json!({}));

    let (p, actions) = d.lumi(json!({"238": 0x0819}));
    assert_eq!(p, json!({}));
    assert_eq!(
        actions,
        [
            Action::set_device_field(DeviceField::Meta("lumiFileVersion".into()), json!(0x0819)),
            Action::set_device_field(DeviceField::SwBuildId, json!("0.0.0_0825")),
        ]
    );

    let r = d.set("hooks_lock", json!("LOCK")).unwrap();
    assert_eq!(r.actions, [lumi_write("1063", dt::UINT8, json!(1))]);
    assert_eq!(r.state, data(json!({"hooks_lock": "LOCK"})));
    let r = d.set("limits_calibration", json!("End")).unwrap();
    assert_eq!(r.actions, [lumi_write("1031", dt::UINT8, json!(2))]);
    assert!(
        d.set("limits_calibration", json!("other"))
            .unwrap()
            .actions
            .is_empty()
    );
    let e = d.set("limits_calibration", json!(1)).unwrap_err();
    assert!(e.to_string().contains("Value is not a string"), "{e}");
}

/// ZNJLBL01LM's motor speed, charging status and battery.
#[test]
fn znjlbl01lm_attributes() {
    let d = Driver::new(ZNJLBL01LM);
    assert_eq!(
        d.lumi(json!({"1032": 2, "1033": 1, "1034": 80})).0,
        json!({"motor_speed": "high", "charging_status": true, "battery": 80})
    );
    // ZNCLBL01LM's keys mean nothing here
    assert_eq!(d.lumi(json!({"1065": 10})).0, json!({}));
}

/// The automatic calibration: nothing when calibrated; else reset, move to an end and wait for
/// the status (0x0421) to leave and reach stopped / blocked, set the end, the same the other
/// way.
#[test]
fn zncldj01lm_automatic_calibration() {
    let d = Driver::new(ZNCLDJ01LM);
    let r = d.set("automatic_calibration", json!("calibrate")).unwrap();
    let [check] = &r.actions[..] else {
        panic!("{:?}", r.actions)
    };
    let resume = |action: &Action, values: Json| {
        continue_with(&d.reg, &d.def, &d.dev, json!({}), action, values)
            .unwrap()
            .actions
    };
    assert!(resume(check, json!({"curtainCalibrated": 1})).is_empty());
    let steps = resume(check, json!({"curtainCalibrated": 0}));
    // goToLiftPercentage (5) with the percentage
    let go = |percent: u8| ("closuresWindowCovering".to_string(), 5, vec![percent]);
    let sent = |a: &Action| {
        let (cluster, id, payload) = command_of(a);
        (cluster.to_string(), id, payload.to_vec())
    };
    let step = |i: usize| -> &Action { &steps[i] };
    assert_eq!(*step(0), lumi_write("1031", dt::UINT8, json!(0)));
    assert!(is_for_device(step(1)), "a log line");
    assert_eq!(*step(2), Action::Wait { ms: 3000 });
    assert_eq!(sent(step(3)), go(100));
    assert_eq!(*step(6), Action::Wait { ms: 1000 });
    assert_eq!(*step(7), lumi_write("1031", dt::UINT8, json!(1)));
    assert_eq!(sent(step(10)), go(0));
    assert_eq!(*step(14), lumi_write("1031", dt::UINT8, json!(2)));
    assert_eq!(steps.len(), 17);

    // the wait: stopped, then moving, then blocked
    let wait = step(5);
    let next = resume(wait, json!({"1057": 2}));
    assert_eq!(next[0], Action::Wait { ms: 500 });
    let next = resume(&next[1], json!({"1057": 1}));
    assert_eq!(next[0], Action::Wait { ms: 500 });
    let next = resume(&next[1], json!({"1057": 1}));
    assert_eq!(next[0], Action::Wait { ms: 500 });
    assert!(resume(&next[1], json!({"1057": 3})).is_empty());
}
