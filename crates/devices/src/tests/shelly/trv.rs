//! Shelly BLU TRV (SBTR-001AEU): herdsman's queues of settings and external inputs, delivered
//! while the valve is awake and confirmed from its feedback.

use serde_json::{Value as Json, json};

use super::*;
use crate::utils::advance_clock;
use crate::{SetResult, ZclOptions};
use protocol::zcl::SendPolicy;

/// The valve, its registry (whose store keeps the queues) and a core stand-in that runs the
/// actions.
struct Valve {
    reg: Registry,
    def: Arc<Definition>,
    dev: DeviceRecord,
}

impl Valve {
    fn new(ieee: &str) -> Self {
        let reg = registry();
        let mut dev = shelly_device("BLU TRV", ieee);
        dev.ep_list = vec![1];
        let def = reg.find_device(&dev).expect("SBTR-001AEU");
        assert_eq!(def.model, "SBTR-001AEU");
        Self { reg, def, dev }
    }

    /// The valve with these hvacThermostat attributes cached on endpoint 1.
    fn caching(self, attributes: Json) -> Self {
        Self {
            dev: cached(self.dev, "hvacThermostat", attributes),
            ..self
        }
    }

    fn set(&self, key: &str, value: Json, options: Json) -> anyhow::Result<SetResult> {
        let message = data(json!({ key: value }));
        let options = data(options);
        let dev = Arc::new(self.dev.test_copy());
        let meta = Meta::new(&self.def, &dev, self.reg.store(), &options, &EMPTY).for_set(&message);
        let index = self.reg.find_converter(&self.def, key).expect("converter");
        Ok(self
            .reg
            .run_set(&self.def, index, key, &message[key], &meta)?)
    }

    /// The payload of `m` and the actions of its responders.
    fn receive(&self, m: &ZclMessage) -> (Json, Vec<Action>) {
        let dev = Arc::new(self.dev.test_copy());
        let meta = Meta::new(&self.def, &dev, self.reg.store(), &EMPTY, &EMPTY);
        let payload = Json::Object(self.reg.convert_from_zigbee(&self.def, m, &meta));
        (payload, self.reg.respond(&self.def, m, &meta))
    }

    fn announce(&self) -> Vec<Action> {
        let dev = Arc::new(self.dev.test_copy());
        let meta = Meta::new(&self.def, &dev, self.reg.store(), &EMPTY, &EMPTY);
        self.reg
            .event_actions(&self.def, DeviceEvent::Announce, &meta)
    }

    /// Runs `actions` as the core does, the requests `fail` picks failing; returns what was
    /// sent (a computed step resumed, an `attempt`'s fallback after a failure).
    fn run(&self, actions: &[Action], fail: impl Fn(&ZclAction) -> bool) -> Vec<Action> {
        let mut sent = vec![];
        self.run_all(actions, &fail, &mut sent);
        sent
    }

    fn run_all(
        &self,
        actions: &[Action],
        fail: &dyn Fn(&ZclAction) -> bool,
        sent: &mut Vec<Action>,
    ) -> bool {
        actions.iter().all(|a| self.run_one(a, fail, sent))
    }

    fn run_one(
        &self,
        a: &Action,
        fail: &dyn Fn(&ZclAction) -> bool,
        sent: &mut Vec<Action>,
    ) -> bool {
        match a {
            Action::ReadThen(_) => {
                let next = device_actions(&self.reg, &self.def, &self.dev, &Payload::new(), a);
                self.run_all(&next, fail, sent)
            }
            Action::Try { actions, fallback } => {
                self.run_all(actions, fail, sent) || self.run_all(fallback, fail, sent)
            }
            Action::Optional(inner) => {
                self.run_one(inner, fail, sent);
                true
            }
            Action::Zcl(z) => {
                sent.push(a.clone());
                !fail(z)
            }
            Action::WithOptions { action, .. } => {
                sent.push(a.clone());
                !fail(action)
            }
            other => {
                sent.push(other.clone());
                true
            }
        }
    }

    /// Runs `actions` with every request answered.
    fn deliver(&self, actions: &[Action]) -> Vec<Action> {
        self.run(actions, |_| false)
    }
}

/// herdsman's `{timeout: 3000, sendPolicy: "immediate"}` (`disableRecovery` for the writes).
fn immediate(disable_recovery: bool) -> ZclOptions {
    ZclOptions {
        send_policy: Some(SendPolicy::Immediate),
        timeout_ms: Some(3000),
        disable_recovery,
        ..ZclOptions::default()
    }
}

fn feedback(attributes: &[&str]) -> Action {
    Action::WithOptions {
        options: immediate(false),
        action: Box::new(ZclAction::read(
            "hvacThermostat",
            attributes.iter().copied(),
        )),
    }
}

fn setting_write(attribute: &str, raw: Json) -> Action {
    Action::WithOptions {
        options: immediate(true),
        action: Box::new(ZclAction::write(
            "hvacThermostat",
            vec![(attribute.into(), None, raw)],
        )),
    }
}

fn remote_sensing_write(value: u8) -> Action {
    let write = ZclAction::write(
        "hvacThermostat",
        vec![("remoteSensing".into(), None, json!(value))],
    );
    Action::Zcl(write.disable_response(true))
}

fn sensor_report(cluster: &str, attribute: &str, value: Json) -> Action {
    Action::WithOptions {
        options: ZclOptions {
            src_endpoint: Some(1),
            ..ZclOptions::default()
        },
        action: Box::new(ZclAction::Report {
            endpoint: None,
            cluster: cluster.into(),
            attributes: vec![(attribute.into(), None, value)],
            manufacturer_code: None,
            server_to_client: true,
            disable_response: true,
        }),
    }
}

fn battery_report() -> ZclMessage {
    msg(
        "genPowerCfg",
        "attributeReport",
        json!({"batteryPercentageRemaining": 180}),
    )
}

/// A setpoint is written right away, read back, and confirmed only by the value written; a
/// wake 5 s later reads it again until it is.
#[test]
fn a_setpoint_is_written_until_the_valve_confirms_it() {
    let valve = Valve::new("0x8c65a3fffe0e0001");
    let r = valve
        .set("occupied_heating_setpoint", json!(21.5), json!({}))
        .unwrap();
    // the last reported value stays until a fresh attribute arrives
    assert_eq!(r.state, Payload::new());
    let write = setting_write("occupiedHeatingSetpoint", json!(2150));
    let read_back = feedback(&["occupiedHeatingSetpoint"]);
    assert_eq!(
        valve.deliver(&r.actions),
        [write.clone(), read_back.clone()]
    );

    // awake again before the retry interval: nothing
    let (_, wake) = valve.receive(&battery_report());
    assert_eq!(valve.deliver(&wake), []);
    // after it, sent but unconfirmed: read back, not written again
    advance_clock(5000);
    let (_, wake) = valve.receive(&battery_report());
    assert_eq!(valve.deliver(&wake), std::slice::from_ref(&read_back));

    // another value reported: written again once the retry interval passed
    advance_clock(5000);
    let mismatch = msg(
        "hvacThermostat",
        "attributeReport",
        json!({"occupiedHeatingSetpoint": 2000}),
    );
    let (payload, retry) = valve.receive(&mismatch);
    assert_eq!(payload["occupied_heating_setpoint"], json!(20));
    assert_eq!(valve.deliver(&retry), [write, read_back]);

    // the value written confirms it: nothing more
    let confirmed = msg(
        "hvacThermostat",
        "readResponse",
        json!({"occupiedHeatingSetpoint": 2150}),
    );
    assert_eq!(valve.deliver(&valve.receive(&confirmed).1), []);
    advance_clock(5000);
    assert_eq!(valve.deliver(&valve.receive(&battery_report()).1), []);
}

/// A write that fails stays queued: read back anyway (the response may have been lost), and
/// written again on the next wake after 5 s.
#[test]
fn a_failed_setting_write_is_retried_when_the_valve_wakes() {
    let valve = Valve::new("0x8c65a3fffe0e0002");
    let r = valve.set("system_mode", json!("heat"), json!({})).unwrap();
    let write = setting_write("systemMode", json!(4));
    let read_back = feedback(&["systemMode"]);
    let writes = |z: &ZclAction| matches!(z, ZclAction::Write { .. });
    assert_eq!(
        valve.run(&r.actions, writes),
        [write.clone(), read_back.clone()]
    );
    advance_clock(5000);
    let (_, wake) = valve.receive(&msg(
        "shellyTRVManualMode",
        "attributeReport",
        json!({"manualMode": 0}),
    ));
    assert_eq!(valve.deliver(&wake), [write, read_back]);
}

/// herdsman's `shellyTRVNormalizeSetting`: ranges and modes checked, tenths of a degree
/// (JavaScript rounding), Fahrenheit's half degrees with `thermostat_unit`.
#[test]
fn settings_are_normalized_like_herdsman() {
    let valve = Valve::new("0x8c65a3fffe0e0003");
    let raw = |key: &str, value: Json, options: Json| {
        let r = valve.set(key, value, options).unwrap();
        let sent = valve.deliver(&r.actions);
        match &sent[0] {
            Action::WithOptions { action, .. } => match action.as_ref() {
                ZclAction::Write { attributes, .. } => attributes[0].2.clone(),
                other => panic!("{other:?}"),
            },
            other => panic!("{other:?}"),
        }
    };
    let fahrenheit = json!({"thermostat_unit": "fahrenheit"});
    // 21 °C = 69.8 °F -> 70 °F = 21.11 °C -> 21.1
    assert_eq!(
        raw("unoccupied_heating_setpoint", json!(21), fahrenheit.clone()),
        json!(2110)
    );
    // a difference: not converted; Math.round(-12.5) is -12
    assert_eq!(
        raw("local_temperature_calibration", json!(-1.25), fahrenheit),
        json!(-12)
    );
    assert_eq!(
        raw("max_heat_setpoint_limit", json!(29.96), json!({})),
        json!(3000)
    );

    let error =
        |key: &str, value: Json| format!("{:#}", valve.set(key, value, json!({})).unwrap_err());
    assert!(error("system_mode", json!("cool")).contains("system_mode must be off, auto or heat"));
    assert!(
        error("occupied_heating_setpoint", json!(31))
            .contains("occupied_heating_setpoint must be between 4 and 30 degrees Celsius")
    );
    assert!(
        error("local_temperature_calibration", json!(-11))
            .contains("local_temperature_calibration must be between -10 and 10 degrees Celsius")
    );
}

/// The external temperature: the remote source enabled, sent as a sensor's report, then read
/// back; confirmed by fresh localTemp and remoteSensing that agree with it. A cached
/// remoteSensing with the bit set needs no write.
#[test]
fn external_temperature_is_reported_and_confirmed() {
    let valve = Valve::new("0x8c65a3fffe0e0004");
    let r = valve
        .set("external_temperature", json!(21.456), json!({}))
        .unwrap();
    let status = data(json!({"external_temperature": 21.46}));
    assert_eq!(r.state, status);
    let read_back = feedback(&["remoteSensing", "localTemp"]);
    assert_eq!(
        valve.deliver(&r.actions),
        [
            Action::PublishState(status),
            remote_sensing_write(1),
            sensor_report("msTemperatureMeasurement", "measuredValue", json!(2146)),
            read_back.clone(),
        ]
    );
    // fresh feedback that agrees confirms it: the request is done
    let agree = msg(
        "hvacThermostat",
        "readResponse",
        json!({"localTemp": 2146, "remoteSensing": 1}),
    );
    let (payload, actions) = valve.receive(&agree);
    assert_eq!(payload["external_temperature"], json!(21.46));
    assert_eq!(valve.deliver(&actions), []);
    advance_clock(5000);
    assert_eq!(valve.deliver(&valve.receive(&battery_report()).1), []);

    let cached = Valve::new("0x8c65a3fffe0e0005").caching(json!({"remoteSensing": 1}));
    let r = cached
        .set("external_temperature", json!(19), json!({}))
        .unwrap();
    let sent = cached.deliver(&r.actions);
    assert_eq!(
        sent[1],
        sensor_report("msTemperatureMeasurement", "measuredValue", json!(1900))
    );

    let error = format!(
        "{:#}",
        valve
            .set("external_temperature", json!(90), json!({}))
            .unwrap_err()
    );
    assert!(
        error.contains("External temperature must be between -40 and 85 °C, got 90"),
        "{error}"
    );
}

/// A temperature that couldn't be sent is sent again when the valve announces itself (after
/// herdsman's 1.5 s between attempts).
#[test]
fn an_unsent_external_temperature_is_retried_on_announce() {
    let valve = Valve::new("0x8c65a3fffe0e0006");
    let r = valve
        .set("external_temperature", json!(20), json!({}))
        .unwrap();
    let reports = |z: &ZclAction| matches!(z, ZclAction::Report { .. });
    let report = sensor_report("msTemperatureMeasurement", "measuredValue", json!(2000));
    assert_eq!(valve.run(&r.actions, reports).last(), Some(&report));
    assert_eq!(valve.deliver(&valve.announce()), []);
    advance_clock(1500);
    assert_eq!(
        valve.deliver(&valve.announce()),
        [
            remote_sensing_write(1),
            report,
            feedback(&["remoteSensing", "localTemp"])
        ]
    );
}

/// External occupancy keeps the temperature's source bit (a pending temperature, or the cached
/// value), is reported as an occupancy sensor's, and is confirmed by the thermostat's
/// occupancy with the remote bit set.
#[test]
fn external_occupancy_is_reported_and_confirmed() {
    let valve = Valve::new("0x8c65a3fffe0e0007").caching(json!({"remoteSensing": 1}));
    let r = valve
        .set("external_occupancy", json!(true), json!({}))
        .unwrap();
    let status = data(json!({"external_occupancy": true}));
    assert_eq!(r.state, status);
    assert_eq!(
        valve.deliver(&r.actions),
        [
            Action::PublishState(status),
            remote_sensing_write(5),
            sensor_report("msOccupancySensing", "occupancy", json!(1)),
            feedback(&["remoteSensing", "occupancy"]),
        ]
    );
    // not confirmed yet (the remote bit is missing): retried on a report after 1.5 s
    advance_clock(1500);
    let unconfirmed = msg(
        "hvacThermostat",
        "attributeReport",
        json!({"occupancy": 1, "remoteSensing": 1}),
    );
    assert_eq!(valve.deliver(&valve.receive(&unconfirmed).1).len(), 3);
    let confirmed = msg(
        "hvacThermostat",
        "readResponse",
        json!({"occupancy": 1, "remoteSensing": 5}),
    );
    assert_eq!(valve.deliver(&valve.receive(&confirmed).1), []);
    advance_clock(1500);
    let later = msg("hvacThermostat", "attributeReport", json!({"occupancy": 0}));
    let (payload, actions) = valve.receive(&later);
    assert_eq!(payload["external_occupancy"], json!(true));
    assert_eq!(valve.deliver(&actions), []);

    let error = format!(
        "{:#}",
        valve
            .set("external_occupancy", json!("yes"), json!({}))
            .unwrap_err()
    );
    assert!(
        error.contains("External occupancy must be true or false, got yes"),
        "{error}"
    );
}

/// Calibration: the command on Shelly's cluster, then alarmMask read back; its bit 2 is the
/// calibration error.
#[test]
fn calibration() {
    let valve = Valve::new("0x8c65a3fffe0e0008");
    let r = valve.set("calibrate", json!("trigger"), json!({})).unwrap();
    assert!(matches!(&r.actions[0], Action::Zcl(ZclAction::Command(c))
        if c.cluster == "shellyTRVManualMode" && c.manufacturer_code == Some(0x1490)));
    assert_eq!(
        r.actions[1],
        Action::Optional(Box::new(feedback(&["alarmMask"])))
    );
    for (mask, ok) in [(0, true), (4, false), (3, true)] {
        let report = msg(
            "hvacThermostat",
            "attributeReport",
            json!({"alarmMask": mask}),
        );
        assert_eq!(
            valve.receive(&report).0["calibration_ok"],
            json!(ok),
            "{mask}"
        );
    }
}
