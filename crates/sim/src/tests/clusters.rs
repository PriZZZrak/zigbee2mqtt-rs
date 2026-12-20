//! The clusters of the ready-made devices.

use zigbee_zcl::foundation::{Global, ReadRecord};
use zigbee_zcl::{attr, cluster_id, status};

use super::*;

const ON_OFF: u16 = cluster_id::ON_OFF;
const LEVEL: u16 = cluster_id::LEVEL_CONTROL;
const CURRENT_LEVEL: u16 = attr::level_control::CURRENT_LEVEL;
const COLOR: u16 = cluster_id::COLOR_CONTROL;

#[tokio::test(start_paused = true)]
async fn on_with_timed_off_switches_off_by_itself() {
    let mut host = Host::new(vec![SimDevice::plug(A)]).await;
    // 10 s, in tenths
    let timed = [0, 100, 0, 0, 0];
    assert_eq!(host.command(A, ON_OFF, 0x42, &timed).await, 0);
    host.run(Duration::from_secs(9)).await;
    assert_eq!(host.number(A, ON_OFF, 0), Some(1.0));
    host.run(Duration::from_secs(1)).await;
    assert_eq!(host.number(A, ON_OFF, 0), Some(0.0));
}

/// Halfway through a transition the lamp has the level in between, and what it reports is the
/// level at the end.
#[tokio::test(start_paused = true)]
async fn a_lamp_dims_over_the_transition_time() {
    let mut host = Host::new(vec![SimDevice::light(A)]).await;
    host.bind(A, LEVEL).await;
    host.configure_reporting(A, LEVEL, (CURRENT_LEVEL, 0, 3600), Value::u8(1))
        .await;
    assert_eq!(host.command(A, ON_OFF, 0x01, &[]).await, 0);
    host.seen.clear();

    // from 254 to 54 in 10 s
    assert_eq!(host.command(A, LEVEL, 0x04, &[54, 100, 0]).await, 0);
    host.run(Duration::from_millis(4900)).await;
    let halfway = host.number(A, LEVEL, CURRENT_LEVEL).unwrap();
    assert!((150.0..=158.0).contains(&halfway), "{halfway}");
    assert_eq!(host.reports(), []);
    host.run(Duration::from_secs(6)).await;
    assert_eq!(host.number(A, LEVEL, CURRENT_LEVEL), Some(54.0));
    assert_eq!(host.reports(), [(LEVEL, CURRENT_LEVEL, Value::u8(54))]);
}

/// Dimmed to the lowest level the lamp goes off, and comes back at the level it had.
#[tokio::test(start_paused = true)]
async fn move_to_level_with_on_off_switches() {
    let mut host = Host::new(vec![SimDevice::light(A)]).await;
    assert_eq!(host.command(A, LEVEL, 0x04, &[100, 0, 0]).await, 0);
    assert_eq!(host.number(A, ON_OFF, 0), Some(1.0));
    assert_eq!(host.command(A, LEVEL, 0x04, &[0, 0, 0]).await, 0);
    assert_eq!(host.number(A, ON_OFF, 0), Some(0.0));
    assert_eq!(host.command(A, ON_OFF, 0x01, &[]).await, 0);
    assert_eq!(host.number(A, LEVEL, CURRENT_LEVEL), Some(100.0));
}

/// Move to level (without on/off) does nothing to a lamp that is off, unless the options in
/// the command say otherwise.
#[tokio::test(start_paused = true)]
async fn execute_if_off_decides_about_a_lamp_that_is_off() {
    let mut host = Host::new(vec![SimDevice::light(A)]).await;
    host.command(A, LEVEL, 0x00, &[10, 0, 0]).await;
    assert_eq!(host.number(A, LEVEL, CURRENT_LEVEL), Some(254.0));
    host.command(A, LEVEL, 0x00, &[10, 0, 0, 1, 1]).await;
    assert_eq!(host.number(A, LEVEL, CURRENT_LEVEL), Some(10.0));
    assert_eq!(host.number(A, ON_OFF, 0), Some(0.0));
}

#[tokio::test(start_paused = true)]
async fn color_commands_change_the_color_mode() {
    const MODE: u16 = attr::color_control::COLOR_MODE;
    const MIREDS: u16 = attr::color_control::COLOR_TEMPERATURE_MIREDS;
    let mut host = Host::new(vec![SimDevice::light(A)]).await;
    host.command(A, ON_OFF, 0x01, &[]).await;
    // x 0x1000, y 0x2000
    host.command(A, COLOR, 0x07, &[0, 0x10, 0, 0x20, 0, 0])
        .await;
    assert_eq!(host.number(A, COLOR, MODE), Some(1.0));
    let x = attr::color_control::CURRENT_X;
    assert_eq!(host.number(A, COLOR, x), Some(4096.0));
    // below the lamp's coldest white
    host.command(A, COLOR, 0x0A, &[50, 0, 0, 0]).await;
    assert_eq!(host.number(A, COLOR, MODE), Some(2.0));
    assert_eq!(host.number(A, COLOR, MIREDS), Some(153.0));
    // warmer, 100 mireds a second, until it is stopped
    host.command(A, COLOR, 0x4B, &[1, 100, 0, 0, 0, 0, 0]).await;
    host.run(Duration::from_millis(900)).await;
    host.command(A, COLOR, 0x47, &[]).await;
    let stopped = host.number(A, COLOR, MIREDS).unwrap();
    assert!((250.0..=270.0).contains(&stopped), "{stopped}");
    host.run(Duration::from_secs(5)).await;
    assert_eq!(host.number(A, COLOR, MIREDS), Some(stopped));
}

/// A cover travels at its speed and can be stopped on the way.
#[tokio::test(start_paused = true)]
async fn a_cover_travels_and_stops() {
    const COVER: u16 = cluster_id::WINDOW_COVERING;
    const LIFT: u16 = attr::window_covering::CURRENT_POSITION_LIFT_PERCENTAGE;
    let mut cover = SimDevice::cover(A);
    cover.travel_time = Duration::from_secs(20);
    let mut host = Host::new(vec![cover]).await;
    host.command(A, COVER, 0x05, &[50]).await;
    host.run(Duration::from_secs(10)).await;
    assert_eq!(host.number(A, COVER, LIFT), Some(50.0));
    // closes; 5 s later it is a quarter further
    host.command(A, COVER, 0x01, &[]).await;
    host.run(Duration::from_millis(4900)).await;
    host.command(A, COVER, 0x02, &[]).await;
    let at = host.number(A, COVER, LIFT).unwrap();
    assert!((74.0..=76.0).contains(&at), "{at}");
    assert_eq!(
        host.command(A, COVER, 0x05, &[101]).await,
        status::INVALID_VALUE
    );
}

#[tokio::test(start_paused = true)]
async fn a_thermostat_keeps_its_setpoint_and_schedule() {
    const THERMOSTAT: u16 = cluster_id::THERMOSTAT;
    let mut host = Host::new(vec![SimDevice::thermostat(A)]).await;
    // heating, 0.5 °C more
    host.command(A, THERMOSTAT, 0x00, &[0, 5]).await;
    let setpoint = attr::thermostat::OCCUPIED_HEATING_SETPOINT;
    assert_eq!(host.number(A, THERMOSTAT, setpoint), Some(2050.0));
    // one transition on Monday: 06:00, 21 °C
    let transition = [0x68, 0x01, 0x34, 0x08];
    let set = [&[1, 0b10, 1][..], &transition].concat();
    assert_eq!(host.command(A, THERMOSTAT, 0x01, &set).await, 0);
    let schedule = host.request(A, THERMOSTAT, 0x02, &[0b10, 1]).await;
    assert_eq!(schedule.payload, set);
}

/// What a device doesn't have is refused as the ZCL says, not ignored.
#[tokio::test(start_paused = true)]
async fn unknown_attributes_commands_and_clusters_are_refused() {
    let light = SimEndpointWithSecret::device();
    let mut host = Host::new(vec![light]).await;
    let read = Global::ReadAttributes(vec![0x0000, 0x7777]);
    let Some(Global::ReadAttributesResponse(records)) = host.global(A, ON_OFF, &read).await else {
        panic!("no read response");
    };
    let expected = [
        ReadRecord {
            attribute: 0,
            status: 0,
            value: Some(Value::bool(false)),
        },
        ReadRecord {
            attribute: 0x7777,
            status: status::UNSUPPORTED_ATTRIBUTE,
            value: None,
        },
    ];
    assert_eq!(records, expected);
    assert_eq!(
        host.command(A, ON_OFF, 0x77, &[]).await,
        status::UNSUP_COMMAND
    );
    assert_eq!(
        host.command(A, 0x0101, 0x00, &[]).await,
        status::UNSUPPORTED_CLUSTER
    );
    // too short
    assert_eq!(
        host.command(A, LEVEL, 0x00, &[1]).await,
        status::MALFORMED_COMMAND
    );
    let wrong_type = Global::WriteAttributes(vec![(CURRENT_LEVEL, Value::u16(1))]);
    let answer = host.global(A, LEVEL, &wrong_type).await;
    let refused = vec![(status::INVALID_DATA_TYPE, Some(CURRENT_LEVEL))];
    assert_eq!(answer, Some(Global::WriteAttributesResponse(refused)));
}

struct SimEndpointWithSecret;

impl SimEndpointWithSecret {
    const CODE: u16 = 0x1234;
    const ATTRIBUTE: u16 = 0xF000;

    /// A lamp with an attribute of its manufacturer.
    fn device() -> SimDevice {
        let mut light = SimDevice::light(A);
        let endpoint = light.endpoints.remove(0);
        light.endpoints.push(endpoint.manufacturer_attribute(
            Self::CODE,
            ON_OFF,
            Self::ATTRIBUTE,
            Value::u8(7),
        ));
        light
    }
}

/// An attribute of a manufacturer is only there for frames with its code.
#[tokio::test(start_paused = true)]
async fn manufacturer_attributes_need_the_code() {
    let mut host = Host::new(vec![SimEndpointWithSecret::device()]).await;
    let read = Global::ReadAttributes(vec![SimEndpointWithSecret::ATTRIBUTE]);
    for (code, expected) in [
        (None, None),
        (Some(0x9999), None),
        (Some(SimEndpointWithSecret::CODE), Some(Value::u8(7))),
    ] {
        let mut frame = global_frame(host.next_seq(), &read);
        frame.header.manufacturer = code;
        let answer = host.ask_within(ANSWER, A, ON_OFF, &frame).await.unwrap();
        assert_eq!(answer.header.manufacturer, code);
        match Global::decode(answer.header.command, &answer.payload) {
            Ok(Global::ReadAttributesResponse(r)) => assert_eq!(r[0].value, expected),
            other => panic!("{other:?}"),
        }
    }
}
