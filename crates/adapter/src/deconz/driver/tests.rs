//! The driver's state machine, frame by frame (herdsman deconz `driver.ts`, `frameParser.ts`).

use super::state::{State, TX_ACK};
use super::*;
use std::time::Duration;
use tokio::sync::oneshot;
use tokio::time::Instant;
use zigbee_deconz::Address;
use zigbee_deconz::ids::{command as cmd, device_state, net_state, param};

/// The requests written since the last call.
fn written(state: &mut State) -> Vec<(Request, u8)> {
    let mut decoder = Decoder::new();
    std::mem::take(&mut state.out)
        .iter()
        .flat_map(|bytes| decoder.push(bytes))
        .map(|f| {
            let f = f.unwrap();
            (Request::decode(&f).unwrap(), f.seq)
        })
        .collect()
}

fn answer(state: &mut State, response: &Response, seq: u8, status: u8, now: Instant) {
    state.on_frame(response.encode(seq, status), now);
}

fn read(param: u8) -> Request {
    Request::ReadParameter {
        param,
        extra: vec![],
    }
}

fn command(state: &mut State, request: Request, now: Instant) -> oneshot::Receiver<Result<Frame>> {
    let (reply, rx) = oneshot::channel();
    state.enqueue(Job::Command { request, reply }, now);
    rx
}

fn aps(state: &mut State, id: u8, now: Instant) -> oneshot::Receiver<Result<()>> {
    let (reply, rx) = oneshot::channel();
    let request = Box::new(ApsRequest {
        request_id: id,
        destination: Address::Nwk(0x1234),
        destination_endpoint: Some(1),
        profile: 0x0104,
        cluster: 6,
        source_endpoint: 1,
        asdu: vec![0x10, 1, 0],
        tx_options: 0,
        radius: 30,
    });
    let timeout = Duration::from_secs(10);
    state.enqueue(
        Job::Aps {
            request,
            timeout,
            reply,
        },
        now,
    );
    rx
}

fn error<T: std::fmt::Debug>(mut rx: oneshot::Receiver<Result<T>>) -> String {
    rx.try_recv().unwrap().unwrap_err().to_string()
}

const CONNECTED_FREE: u8 = net_state::CONNECTED | device_state::REQUEST_FREE;

/// A state past its first tick (the watchdog written and answered).
fn started(now: Instant) -> State {
    let mut state = State::new(now);
    state.tick(now);
    let sent = written(&mut state);
    assert_eq!(
        sent[0].0,
        Request::WriteParameter {
            param: param::WATCHDOG_TTL,
            value: 600u32.to_le_bytes().to_vec()
        }
    );
    let response = Response::WriteParameter {
        param: param::WATCHDOG_TTL,
    };
    answer(&mut state, &response, sent[0].1, status::SUCCESS, now);
    written(&mut state);
    state
}

#[tokio::test]
async fn commands_go_one_at_a_time_and_answers_resolve_them() {
    let now = Instant::now();
    let mut state = started(now);
    let mut first = command(&mut state, read(param::NWK_PANID), now);
    let mut second = command(&mut state, read(param::MAC_ADDRESS), now);
    let sent = written(&mut state);
    assert_eq!(sent.len(), 1, "the second waits for the first's answer");
    assert_eq!(sent[0].0, read(param::NWK_PANID));

    let response = Response::ReadParameter {
        param: param::NWK_PANID,
        value: vec![0x62, 0x1a],
    };
    answer(&mut state, &response, sent[0].1, status::SUCCESS, now);
    assert_eq!(
        first.try_recv().unwrap().unwrap().payload,
        [3, 0, 5, 0x62, 0x1a]
    );
    let sent = written(&mut state);
    assert_eq!(sent[0].0, read(param::MAC_ADDRESS));

    // an unsupported parameter is an answer (herdsman `null`), another failure an error
    state.on_frame(
        Frame::new(cmd::READ_PARAMETER, sent[0].1, status::UNSUPPORTED, vec![]),
        now,
    );
    assert_eq!(
        second.try_recv().unwrap().unwrap().status,
        status::UNSUPPORTED
    );
    let write = Request::WriteParameter {
        param: param::NWK_PANID,
        value: vec![1, 2],
    };
    let rx = command(&mut state, write, now);
    let sent = written(&mut state);
    state.on_frame(
        Frame::new(
            cmd::WRITE_PARAMETER,
            sent[0].1,
            status::INVALID_VALUE,
            vec![],
        ),
        now,
    );
    assert_eq!(
        error(rx),
        "Command WriteParameter failed with status: InvalidValue"
    );
}

/// herdsman `processBusyQueueTimeouts` and the 2 s transmit timeout.
#[tokio::test]
async fn an_unanswered_command_times_out() {
    let now = Instant::now();
    let mut state = started(now);
    let rx = command(&mut state, read(param::NWK_PANID), now);
    let seq = written(&mut state)[0].1;
    state.tick(now + Duration::from_millis(2100));
    // the line is free again: the device state is polled
    assert_eq!(written(&mut state)[0].0, Request::DeviceState);
    state.tick(now + Duration::from_millis(10_100));
    assert_eq!(
        error(rx),
        format!("Timeout for queued command ReadParameter, seq: {seq}")
    );
}

/// herdsman `handleApsQueueOnDeviceState`: the device state says what to read or send next.
#[tokio::test]
async fn the_device_state_drives_aps_traffic() {
    let now = Instant::now();
    let mut state = started(now);
    let mut rx = aps(&mut state, 9, now);
    assert!(written(&mut state).is_empty(), "sent once a slot is free");

    state.tick(now);
    let sent = written(&mut state);
    assert_eq!(sent[0].0, Request::DeviceState);
    let response = Response::DeviceState {
        device_state: CONNECTED_FREE,
    };
    answer(&mut state, &response, sent[0].1, status::SUCCESS, now);
    let sent = written(&mut state);
    let Request::ApsDataRequest(request) = &sent[0].0 else {
        panic!("{sent:?}");
    };
    assert_eq!(request.request_id, 9);
    let response = Response::ApsDataRequest {
        device_state: net_state::CONNECTED | device_state::CONFIRM_PENDING,
        request_id: 9,
    };
    answer(&mut state, &response, sent[0].1, status::SUCCESS, now);
    let sent = written(&mut state);
    assert_eq!(sent[0].0, Request::ApsDataConfirm);
    let confirm = Response::ApsDataConfirm(Box::new(zigbee_deconz::ApsConfirm {
        device_state: net_state::CONNECTED | device_state::INDICATION_PENDING,
        request_id: 9,
        destination: Address::Nwk(0x1234),
        destination_endpoint: Some(1),
        source_endpoint: 1,
        status: 0,
    }));
    answer(&mut state, &confirm, sent[0].1, status::SUCCESS, now);
    assert!(rx.try_recv().unwrap().is_ok());
    assert_eq!(written(&mut state)[0].0, Request::ApsDataIndication);
}

/// herdsman `parseApsConfirmResponse`: a failed unicast is sent once more with APS
/// acknowledgements, then fails with the confirm's status.
#[tokio::test]
async fn a_failed_unicast_is_sent_again_with_acknowledgements() {
    let now = Instant::now();
    let mut state = started(now);
    let rx = aps(&mut state, 3, now);
    for tx_options in [0, TX_ACK] {
        let response = Response::DeviceState {
            device_state: CONNECTED_FREE,
        };
        state.tick(now);
        let seq = written(&mut state)[0].1;
        answer(&mut state, &response, seq, status::SUCCESS, now);
        let sent = written(&mut state);
        let Request::ApsDataRequest(request) = &sent[0].0 else {
            panic!("{sent:?}");
        };
        assert_eq!(request.tx_options, tx_options);
        let response = Response::ApsDataRequest {
            device_state: net_state::CONNECTED,
            request_id: 3,
        };
        answer(&mut state, &response, sent[0].1, status::SUCCESS, now);
        state.on_confirm(3, 0xe9, now);
    }
    assert_eq!(
        error(rx),
        "Failed APS-DATA.request with confirm status: MacNoAck (0xe9)"
    );
}

/// The firmware refusing the request (no network) fails it; one without a confirm in time
/// fails with herdsman's timeout.
#[tokio::test]
async fn refused_and_unconfirmed_requests_fail() {
    let now = Instant::now();
    let mut state = started(now);
    let refused = aps(&mut state, 1, now);
    let unconfirmed = aps(&mut state, 2, now);
    let free = Response::DeviceState {
        device_state: CONNECTED_FREE,
    };
    state.tick(now);
    let seq = written(&mut state)[0].1;
    answer(&mut state, &free, seq, status::SUCCESS, now);
    let seq = written(&mut state)[0].1;
    state.on_frame(
        Frame::new(cmd::APS_DATA_REQUEST, seq, status::NO_NETWORK, vec![]),
        now,
    );
    assert_eq!(
        error(refused),
        "Command ApsDataRequest failed with status: NoNetwork"
    );

    state.tick(now);
    let seq = written(&mut state)[0].1;
    answer(&mut state, &free, seq, status::SUCCESS, now);
    let seq = written(&mut state)[0].1;
    let accepted = Response::ApsDataRequest {
        device_state: net_state::CONNECTED,
        request_id: 2,
    };
    answer(&mut state, &accepted, seq, status::SUCCESS, now);
    state.tick(now + Duration::from_millis(10_100));
    assert_eq!(
        error(unconfirmed),
        format!("Timeout for APS-DATA.request, seq: {seq}")
    );
}

#[tokio::test]
async fn a_lost_port_fails_everything_waiting() {
    let now = Instant::now();
    let mut state = started(now);
    let command = command(&mut state, read(param::NWK_PANID), now);
    let request = aps(&mut state, 1, now);
    state.fail_all("port closed");
    assert_eq!(error(command), "deCONZ port down: port closed");
    assert_eq!(error(request), "deCONZ port down: port closed");
}

/// What the firmware sends unasked: the state of a `DEVICE_STATE_CHANGED`, a Green Power frame.
#[tokio::test]
async fn notices_are_handled() {
    let now = Instant::now();
    let mut state = started(now);
    let changed = Response::DeviceStateChanged {
        device_state: net_state::CONNECTED | device_state::INDICATION_PENDING,
    };
    answer(&mut state, &changed, 77, status::SUCCESS, now);
    assert_eq!(written(&mut state)[0].0, Request::ApsDataIndication);
    state.on_frame(
        Frame::new(cmd::ZIGBEE_GREEN_POWER, 5, 0, vec![2, 0, 0x8c, 0x30]),
        now,
    );
    assert!(matches!(
        state.received.as_slice(),
        [Incoming::GreenPower { seq: 5, payload }] if payload == &[0x8c, 0x30]
    ));
}
