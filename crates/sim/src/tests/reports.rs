//! Reporting as it was configured.

use zigbee_zcl::{attr, cluster_id, foundation, status};

use super::*;
use crate::ReportTiming;

const TEMPERATURE: u16 = cluster_id::TEMPERATURE_MEASUREMENT;
const VALUE: u16 = attr::temperature_measurement::MEASURED_VALUE;

async fn sensor(reports: ReportTiming) -> Host {
    let mut host = Host::with(SimConfig {
        devices: vec![SimDevice::temperature_humidity_sensor(A)],
        reports,
        ..SimConfig::default()
    })
    .await;
    host.bind(A, TEMPERATURE).await;
    // at least 10 s apart, at most 60 s, for a change of 0.5 °C
    host.configure_reporting(A, TEMPERATURE, (VALUE, 10, 60), Value::i16(50))
        .await;
    host.seen.clear();
    host
}

fn report(v: i16) -> Vec<(u16, u16, Value)> {
    vec![(TEMPERATURE, VALUE, Value::i16(v))]
}

#[tokio::test(start_paused = true)]
async fn reports_at_every_change_by_default() {
    let mut host = sensor(ReportTiming::EveryChange).await;
    let sent = host
        .sim
        .set_attribute(A, 1, TEMPERATURE, VALUE, Value::i16(2001));
    assert_eq!(sent, 1);
    host.run(ANSWER).await;
    assert_eq!(host.reports(), report(2001));
    host.run(Duration::from_secs(120)).await;
    assert_eq!(host.reports(), []);
}

#[tokio::test(start_paused = true)]
async fn reports_follow_their_configuration() {
    let mut host = sensor(ReportTiming::AsConfigured).await;
    let set = |h: &Host, v| {
        (h.sim).set_attribute(A, 1, TEMPERATURE, VALUE, Value::i16(v));
    };
    // too small a change
    host.run(Duration::from_secs(20)).await;
    set(&host, 2020);
    host.run(Duration::from_secs(1)).await;
    assert_eq!(host.reports(), []);
    set(&host, 2060);
    host.run(Duration::from_secs(1)).await;
    assert_eq!(host.reports(), report(2060));
    // too early: it waits for the minimum interval
    set(&host, 2200);
    host.run(Duration::from_secs(8)).await;
    assert_eq!(host.reports(), []);
    host.run(Duration::from_secs(2)).await;
    assert_eq!(host.reports(), report(2200));
    // nothing changes: the maximum interval
    host.run(Duration::from_secs(58)).await;
    assert_eq!(host.reports(), []);
    host.run(Duration::from_secs(2)).await;
    assert_eq!(host.reports(), report(2200));
}

#[tokio::test(start_paused = true)]
async fn the_reporting_configuration_is_read_back() {
    let mut host = sensor(ReportTiming::EveryChange).await;
    let read = Global::Other {
        command: foundation::id::READ_REPORTING_CONFIGURATION,
        // the measured value, and the tolerance it doesn't report
        payload: vec![0, 0, 0, 0, 1, 0],
    };
    let answer = host.global(A, TEMPERATURE, &read).await;
    let Some(Global::Other { command, payload }) = answer else {
        panic!("{answer:?}");
    };
    assert_eq!(
        command,
        foundation::id::READ_REPORTING_CONFIGURATION_RESPONSE
    );
    let measured = [0, 0, 0, 0, 0x29, 10, 0, 60, 0, 50, 0];
    let minimum = [status::NOT_FOUND, 0, 1, 0];
    assert_eq!(payload, [&measured[..], &minimum].concat());
}

/// A maximum interval of 0xFFFF ends the reports.
#[tokio::test(start_paused = true)]
async fn reporting_is_switched_off() {
    let mut host = sensor(ReportTiming::AsConfigured).await;
    host.configure_reporting(A, TEMPERATURE, (VALUE, 0, 0xFFFF), Value::i16(0))
        .await;
    host.sim
        .set_attribute(A, 1, TEMPERATURE, VALUE, Value::i16(3000));
    host.run(Duration::from_secs(120)).await;
    assert_eq!(host.reports(), []);
}
