//! The driver's state (herdsman deconz driver's queues and transmit state, frame parser): its
//! methods take a frame or a tick and queue what to write in `out` and what was received in
//! `received`, so the I/O loop (`super::run`) stays apart.

use std::collections::VecDeque;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use tokio::sync::oneshot;
use tokio::time::Instant;
use zigbee_deconz::ids::{command as cmd, device_state, net_state, param, status};
use zigbee_deconz::{Address, ApsRequest, Frame, Request, Response};

use super::{Incoming, Job};

/// herdsman: the frame in flight no longer blocks the next one after 2 s
const TX_TIMEOUT: Duration = Duration::from_secs(2);
/// herdsman `processBusyQueueTimeouts`: a command without response fails after 10 s
const COMMAND_TIMEOUT: Duration = Duration::from_secs(10);
/// herdsman `needWatchdogReset`: every 300 s the watchdog is set to 600 s
const WATCHDOG_INTERVAL: Duration = Duration::from_secs(300);
const WATCHDOG_TTL: u32 = 600;
/// APS transmit option: acknowledged
pub(super) const TX_ACK: u8 = 0x04;

/// A command waiting for its answer.
struct Busy {
    command: u8,
    seq: u8,
    sent: Instant,
    reply: oneshot::Sender<Result<Frame>>,
}

/// An APS request, queued or waiting for its confirm.
struct Aps {
    request: Box<ApsRequest>,
    timeout: Duration,
    reply: oneshot::Sender<Result<()>>,
    /// the frame's sequence number and when it was sent
    sent: Option<(u8, Instant)>,
}

/// The driver's state; its methods queue the frames to write in `out`.
pub(super) struct State {
    seq: u8,
    /// the frame in flight: command, sequence number, when it was sent
    tx: Option<(u8, u8, Instant)>,
    queue: VecDeque<(Request, oneshot::Sender<Result<Frame>>)>,
    busy: Option<Busy>,
    aps_queue: VecDeque<Aps>,
    aps_busy: Vec<Aps>,
    device_state: u8,
    watchdog_due: Instant,
    pub(super) out: Vec<Vec<u8>>,
    pub(super) received: Vec<Incoming>,
}

impl State {
    pub(super) fn new(now: Instant) -> Self {
        Self {
            seq: 0,
            tx: None,
            queue: VecDeque::new(),
            busy: None,
            aps_queue: VecDeque::new(),
            aps_busy: Vec::new(),
            device_state: 0,
            watchdog_due: now,
            out: Vec::new(),
            received: Vec::new(),
        }
    }

    /// herdsman `nextSeqNumber`: 1 to 254
    fn next_seq(&mut self) -> u8 {
        self.seq = if self.seq >= 254 { 1 } else { self.seq + 1 };
        self.seq
    }

    /// Writes `request`; it is in flight until its answer or [`TX_TIMEOUT`].
    fn send(&mut self, request: &Request, now: Instant) -> Result<u8> {
        let seq = self.next_seq();
        let bytes = request.encode(seq).encode();
        // herdsman `sendRequest`
        if bytes.len() >= 256 {
            bail!("send unexpected long slip frame");
        }
        self.out.push(bytes);
        self.tx = Some((request.command(), seq, now));
        Ok(seq)
    }

    fn idle(&self) -> bool {
        self.tx.is_none()
    }

    /// Queues a job; a command goes out right away when nothing is in flight (herdsman queues
    /// its startup reads at once, so one follows the other without waiting for a tick).
    pub(super) fn enqueue(&mut self, job: Job, now: Instant) {
        match job {
            Job::Command { request, reply } => {
                self.queue.push_back((request, reply));
                self.process_queue(now);
            }
            Job::Aps {
                request,
                timeout,
                reply,
            } => self.aps_queue.push_back(Aps {
                request,
                timeout,
                reply,
                sent: None,
            }),
        }
    }

    pub(super) fn tick(&mut self, now: Instant) {
        if let Some((command, seq, sent)) = self.tx
            && now.duration_since(sent) > TX_TIMEOUT
        {
            tracing::debug!("tx timeout for cmd: {command:02x}, seq: {seq}");
            self.tx = None;
        }
        self.expire(now);
        if now >= self.watchdog_due {
            // herdsman `resetWatchdog`; its answer only logs
            self.watchdog_due = now + WATCHDOG_INTERVAL;
            let (reply, _) = oneshot::channel();
            let value = WATCHDOG_TTL.to_le_bytes().to_vec();
            let request = Request::WriteParameter {
                param: param::WATCHDOG_TTL,
                value,
            };
            self.queue.push_back((request, reply));
        }
        self.process_queue(now);
        if self.idle() {
            self.device_state = 0;
            let _ = self.send(&Request::DeviceState, now);
        }
    }

    /// herdsman `processBusyQueueTimeouts` / `processApsBusyQueueTimeouts`
    fn expire(&mut self, now: Instant) {
        if let Some(busy) = self
            .busy
            .take_if(|b| now.duration_since(b.sent) > COMMAND_TIMEOUT)
        {
            let name = command_name(busy.command);
            let error = anyhow!("Timeout for queued command {name}, seq: {}", busy.seq);
            let _ = busy.reply.send(Err(error));
        }
        let (expired, waiting) = std::mem::take(&mut self.aps_busy)
            .into_iter()
            .partition(|a| {
                a.sent
                    .is_some_and(|(_, at)| now.duration_since(at) > a.timeout)
            });
        self.aps_busy = waiting;
        for aps in expired {
            let seq = aps.sent.map_or(0, |(seq, _)| seq);
            let error = anyhow!("Timeout for APS-DATA.request, seq: {seq}");
            let _ = aps.reply.send(Err(error));
        }
    }

    /// herdsman `processQueue`: the next command, once the previous one was answered.
    fn process_queue(&mut self, now: Instant) {
        if self.busy.is_some() || !self.idle() {
            return;
        }
        let Some((request, reply)) = self.queue.pop_front() else {
            return;
        };
        match self.send(&request, now) {
            Ok(seq) => {
                self.busy = Some(Busy {
                    command: request.command(),
                    seq,
                    sent: now,
                    reply,
                });
            }
            Err(e) => {
                let _ = reply.send(Err(e));
            }
        }
    }

    /// herdsman `handleApsQueueOnDeviceState`
    fn on_device_state(&mut self, now: Instant) {
        if !self.idle() || self.device_state & device_state::NETWORK_MASK != net_state::CONNECTED {
            return;
        }
        let state = self.device_state;
        if state & device_state::CONFIRM_PENDING != 0 {
            self.device_state = 0;
            let _ = self.send(&Request::ApsDataConfirm, now);
        } else if state & device_state::INDICATION_PENDING != 0 {
            self.device_state = 0;
            let _ = self.send(&Request::ApsDataIndication, now);
        } else if state & device_state::REQUEST_FREE != 0 {
            self.device_state = 0;
            self.process_aps_queue(now);
        }
    }

    /// herdsman `processApsQueue`: one APS request.
    fn process_aps_queue(&mut self, now: Instant) {
        let Some(mut aps) = self.aps_queue.pop_front() else {
            return;
        };
        match self.send(&Request::ApsDataRequest(aps.request.clone()), now) {
            Ok(seq) => {
                aps.sent = Some((seq, now));
                self.aps_busy.push(aps);
            }
            Err(e) => {
                let _ = aps.reply.send(Err(e));
            }
        }
    }

    fn set_device_state(&mut self, state: u8, now: Instant) {
        self.device_state = state;
        self.on_device_state(now);
    }

    pub(super) fn on_frame(&mut self, frame: Frame, now: Instant) {
        if self
            .tx
            .is_some_and(|(command, seq, _)| command == frame.command && seq == frame.seq)
        {
            self.tx = None;
        }
        match frame.command {
            cmd::APS_DATA_REQUEST => self.on_aps_request_answer(&frame, now),
            cmd::APS_DATA_CONFIRM if frame.status == status::SUCCESS => {
                if let Ok(Response::ApsDataConfirm(c)) = Response::decode(&frame) {
                    self.on_confirm(c.request_id, c.status, now);
                    self.set_device_state(c.device_state, now);
                }
            }
            cmd::APS_DATA_INDICATION if frame.status == status::SUCCESS => {
                match Response::decode(&frame) {
                    Ok(Response::ApsDataIndication(i)) => {
                        let state = i.device_state;
                        self.received.push(Incoming::Aps(i));
                        self.set_device_state(state, now);
                    }
                    Ok(_) => {}
                    Err(e) => tracing::debug!("Response APS-DATA.indication error: {e}"),
                }
            }
            cmd::ZIGBEE_GREEN_POWER if frame.status == status::SUCCESS => {
                let payload = frame.payload.get(2..).unwrap_or_default().to_vec();
                self.received.push(Incoming::GreenPower {
                    seq: frame.seq,
                    payload,
                });
            }
            cmd::DEVICE_STATE | cmd::DEVICE_STATE_CHANGED => {
                self.answer(&frame);
                if let Some(&state) = frame.payload.first() {
                    self.set_device_state(state, now);
                }
            }
            _ => self.answer(&frame),
        }
        self.process_queue(now);
    }

    /// The answer to the command in `busy` (herdsman `processFrame`).
    fn answer(&mut self, frame: &Frame) {
        let Some(busy) = self
            .busy
            .take_if(|b| b.command == frame.command && b.seq == frame.seq)
        else {
            return;
        };
        let ok = frame.status == status::SUCCESS
            || (frame.status == status::UNSUPPORTED && frame.command == cmd::READ_PARAMETER);
        let result = if ok {
            Ok(frame.clone())
        } else {
            Err(anyhow!(
                "Command {} failed with status: {}",
                command_name(frame.command),
                status_name(frame.status)
            ))
        };
        let _ = busy.reply.send(result);
    }

    /// The answer to an `APS_DATA_REQUEST`: accepted (the confirm follows) or refused.
    fn on_aps_request_answer(&mut self, frame: &Frame, now: Instant) {
        let Some(i) = self
            .aps_busy
            .iter()
            .position(|a| a.sent.is_some_and(|(seq, _)| seq == frame.seq))
        else {
            return;
        };
        if frame.status == status::SUCCESS {
            if let Ok(Response::ApsDataRequest { device_state, .. }) = Response::decode(frame) {
                self.set_device_state(device_state, now);
            }
            return;
        }
        let aps = self.aps_busy.remove(i);
        let error = anyhow!(
            "Command ApsDataRequest failed with status: {}",
            status_name(frame.status)
        );
        let _ = aps.reply.send(Err(error));
    }

    /// herdsman `parseApsConfirmResponse`: a failed unicast without APS acknowledgements is
    /// sent once more with them, while its time lasts.
    pub(super) fn on_confirm(&mut self, request_id: u8, confirm: u8, now: Instant) {
        let Some(i) = self
            .aps_busy
            .iter()
            .position(|a| a.request.request_id == request_id)
        else {
            tracing::debug!(
                "Response APS-DATA.confirm request id {request_id} but no matching request"
            );
            return;
        };
        let mut aps = self.aps_busy.remove(i);
        if confirm == status::SUCCESS {
            let _ = aps.reply.send(Ok(()));
            return;
        }
        let time_left = aps
            .sent
            .is_some_and(|(_, at)| now.duration_since(at) < aps.timeout);
        let unicast = matches!(aps.request.destination, Address::Nwk(_));
        if aps.request.tx_options == 0 && time_left && unicast {
            tracing::debug!("Resend request with APS ACK enabled, request id: {request_id}");
            aps.request.tx_options = TX_ACK;
            self.aps_queue.push_back(aps);
        } else {
            let error = anyhow!(
                "Failed APS-DATA.request with confirm status: {} ({confirm:#04x})",
                aps_status_name(confirm)
            );
            let _ = aps.reply.send(Err(error));
        }
    }

    /// herdsman `cleanupAllQueues`
    pub(super) fn fail_all(&mut self, reason: &str) {
        fn down<T>(reason: &str) -> Result<T> {
            Err(anyhow!("deCONZ port down: {reason}"))
        }
        for (_, reply) in self.queue.drain(..) {
            let _ = reply.send(down(reason));
        }
        if let Some(busy) = self.busy.take() {
            let _ = busy.reply.send(down(reason));
        }
        for aps in self.aps_queue.drain(..).chain(self.aps_busy.drain(..)) {
            let _ = aps.reply.send(down(reason));
        }
    }
}

/// herdsman `FirmwareCommand` names
fn command_name(command: u8) -> String {
    match command {
        cmd::DEVICE_STATE => "Status".into(),
        cmd::DEVICE_STATE_CHANGED => "StatusChangeIndication".into(),
        cmd::VERSION => "FirmwareVersion".into(),
        cmd::READ_PARAMETER => "ReadParameter".into(),
        cmd::WRITE_PARAMETER => "WriteParameter".into(),
        cmd::CHANGE_NETWORK_STATE => "ChangeNetworkState".into(),
        cmd::APS_DATA_REQUEST => "ApsDataRequest".into(),
        cmd::APS_DATA_CONFIRM => "ApsDataConfirm".into(),
        cmd::APS_DATA_INDICATION => "ApsDataIndication".into(),
        other => format!("0x{other:02x}"),
    }
}

/// herdsman `CommandStatus` names
fn status_name(status: u8) -> String {
    match status {
        status::SUCCESS => "Success".into(),
        status::FAILURE => "Failure".into(),
        status::BUSY => "Busy".into(),
        status::TIMEOUT => "Timeout".into(),
        status::UNSUPPORTED => "Unsupported".into(),
        status::ERROR => "Error".into(),
        status::NO_NETWORK => "NoNetwork".into(),
        status::INVALID_VALUE => "InvalidValue".into(),
        other => other.to_string(),
    }
}

/// herdsman `ApsStatusCode` names
fn aps_status_name(status: u8) -> &'static str {
    match status {
        0xa7 => "ApsNoAck",
        0xd0 => "NwkRouteDiscoveryFailed",
        0xd1 => "NwkRouteError",
        0xd2 => "NwkBroadcastTableFull",
        0xe1 => "MacNoChannelAccess",
        0xe8 => "MacInvalidParameterStatus",
        0xe9 => "MacNoAck",
        0xea => "MacNoBeacon",
        0xf0 => "MacTransactionExpired",
        _ => "unknown",
    }
}
