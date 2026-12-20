//! The host side of the deCONZ serial protocol (zigbee-herdsman deconz `driver.ts`), on the
//! frames and messages of `zigbee-deconz`.
//!
//! One frame is in flight at a time. Every 100 ms, while nothing is in flight, the driver reads
//! the device state. That state (from any frame that carries one) says what to do next: read
//! an APS confirm, read a received frame, or send a queued APS request while the firmware has
//! a free slot. Commands (parameters, version, network state) wait in their own queue, one
//! sent at a time.

mod state;

use std::time::Duration;

use anyhow::{Result, anyhow, bail};
use protocol::pace::Pace;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::{mpsc, oneshot};
use tokio::time::Instant;
use zigbee_deconz::ids::status;
use zigbee_deconz::{ApsIndication, ApsRequest, Decoder, Frame, Request, Response};

use state::State;

/// herdsman `tickTimer`
const TICK: Duration = Duration::from_millis(100);

/// What the firmware sent that isn't an answer.
#[derive(Debug)]
pub(super) enum Incoming {
    /// A received APS frame.
    Aps(Box<ApsIndication>),
    /// A `ZGP_DATA_INDICATION`: its sequence number and payload (after the payload length).
    GreenPower { seq: u8, payload: Vec<u8> },
    /// The port is gone.
    Down(String),
}

enum Job {
    Command {
        request: Request,
        reply: oneshot::Sender<Result<Frame>>,
    },
    Aps {
        request: Box<ApsRequest>,
        timeout: Duration,
        reply: oneshot::Sender<Result<()>>,
    },
}

/// A handle on the driver task; the task ends when the last handle is dropped.
#[derive(Clone)]
pub(super) struct Driver {
    jobs: mpsc::Sender<Job>,
}

impl Driver {
    /// Starts the driver on `io`; what the firmware sends on its own arrives on the receiver.
    pub(super) fn spawn<T>(io: T, pace: Pace) -> (Self, mpsc::Receiver<Incoming>)
    where
        T: AsyncRead + AsyncWrite + Send + 'static,
    {
        let (jobs_tx, jobs) = mpsc::channel(64);
        let (incoming_tx, incoming) = mpsc::channel(256);
        tokio::spawn(run(io, pace, jobs, incoming_tx));
        (Self { jobs: jobs_tx }, incoming)
    }

    /// Sends a command and returns its answer (a failed status is an error, except for an
    /// unsupported parameter, see [`Driver::read`]).
    async fn command(&self, request: Request) -> Result<Frame> {
        let (reply, answer) = oneshot::channel();
        self.jobs
            .send(Job::Command { request, reply })
            .await
            .map_err(|_| anyhow!("deCONZ port closed"))?;
        answer.await.map_err(|_| anyhow!("deCONZ port closed"))?
    }

    /// `VERSION`: the firmware version.
    pub(super) async fn version(&self) -> Result<u32> {
        match Response::decode(&self.command(Request::Version).await?)? {
            Response::Version { version } => Ok(version),
            other => bail!("unexpected answer {other:?}"),
        }
    }

    /// `DEVICE_STATE`
    pub(super) async fn device_state(&self) -> Result<u8> {
        match Response::decode(&self.command(Request::DeviceState).await?)? {
            Response::DeviceState { device_state } => Ok(device_state),
            other => bail!("unexpected answer {other:?}"),
        }
    }

    /// `CHANGE_NETWORK_STATE`
    pub(super) async fn change_network_state(&self, state: u8) -> Result<()> {
        self.command(Request::ChangeNetworkState { state }).await?;
        Ok(())
    }

    /// A parameter's value; `None` when the firmware doesn't support it (herdsman `null`).
    pub(super) async fn read(&self, param: u8, extra: &[u8]) -> Result<Option<Vec<u8>>> {
        let request = Request::ReadParameter {
            param,
            extra: extra.to_vec(),
        };
        let frame = self.command(request).await?;
        if frame.status != status::SUCCESS {
            return Ok(None);
        }
        match Response::decode(&frame)? {
            Response::ReadParameter { value, .. } => Ok(Some(value)),
            other => bail!("unexpected answer {other:?}"),
        }
    }

    pub(super) async fn write(&self, param: u8, value: &[u8]) -> Result<()> {
        let request = Request::WriteParameter {
            param,
            value: value.to_vec(),
        };
        self.command(request).await?;
        Ok(())
    }

    /// Sends an APS frame and waits for its confirm, at most `timeout` from when it was sent.
    pub(super) async fn aps(&self, request: ApsRequest, timeout: Duration) -> Result<()> {
        let (reply, answer) = oneshot::channel();
        let job = Job::Aps {
            request: Box::new(request),
            timeout,
            reply,
        };
        self.jobs
            .send(job)
            .await
            .map_err(|_| anyhow!("deCONZ port closed"))?;
        answer.await.map_err(|_| anyhow!("deCONZ port closed"))?
    }
}

async fn run<T>(io: T, pace: Pace, mut jobs: mpsc::Receiver<Job>, incoming: mpsc::Sender<Incoming>)
where
    T: AsyncRead + AsyncWrite + Send + 'static,
{
    let (mut read, mut write) = tokio::io::split(io);
    let mut decoder = Decoder::new();
    let mut state = State::new(Instant::now());
    // `interval` panics on zero
    let mut tick = tokio::time::interval(pace.of(TICK).max(Duration::from_millis(1)));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut buf = [0u8; 256];
    let reason = loop {
        tokio::select! {
            n = read.read(&mut buf) => match n {
                Ok(0) => break "port closed".to_string(),
                Err(e) => break format!("read: {e}"),
                Ok(n) => {
                    for frame in decoder.push(buf.get(..n).unwrap_or_default()) {
                        match frame {
                            Ok(frame) => state.on_frame(frame, Instant::now()),
                            Err(e) => tracing::debug!("<-- error '{e}'"),
                        }
                    }
                }
            },
            job = jobs.recv() => match job {
                Some(job) => state.enqueue(job, Instant::now()),
                None => return,
            },
            _ = tick.tick() => state.tick(Instant::now()),
        }
        let mut failed = None;
        for bytes in std::mem::take(&mut state.out) {
            if let Err(e) = write.write_all(&bytes).await {
                failed = Some(format!("write: {e}"));
                break;
            }
        }
        if let Some(reason) = failed {
            break reason;
        }
        for event in std::mem::take(&mut state.received) {
            let _ = incoming.send(event).await;
        }
    };
    tracing::warn!("deCONZ port down: {reason}");
    state.fail_all(&reason);
    let _ = incoming.send(Incoming::Down(reason)).await;
}

#[cfg(test)]
mod tests;
