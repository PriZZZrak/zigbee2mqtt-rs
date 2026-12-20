use parking_lot::Mutex;
use std::sync::Arc;
use std::sync::atomic::AtomicUsize;

use rsezsp::ash::{AshFrame, encode};
use rsezsp::transport::TransportError;

use super::*;

/// Reads from a channel the test feeds; counts reads and records writes.
struct ChannelTransport {
    incoming: mpsc::UnboundedReceiver<Vec<u8>>,
    reads: Arc<AtomicUsize>,
    written: Arc<Mutex<Vec<u8>>>,
}

impl Transport for ChannelTransport {
    async fn write(&mut self, data: &[u8]) -> Result<(), TransportError> {
        self.written.lock().extend_from_slice(data);
        Ok(())
    }

    async fn read(&mut self) -> Result<Vec<u8>, TransportError> {
        self.reads.fetch_add(1, Ordering::Relaxed);
        self.incoming.recv().await.ok_or(TransportError::Closed)
    }
}

fn ash_data(frame_num: u8, ack_num: u8, ezsp: Vec<u8>) -> Vec<u8> {
    encode(&AshFrame::Data {
        frame_num,
        ack_num,
        retransmit: false,
        payload: ezsp,
    })
    .unwrap()
}

struct Running {
    to_ncp: mpsc::UnboundedSender<Vec<u8>>,
    events: mpsc::Receiver<AdapterEvent>,
    reads: Arc<AtomicUsize>,
    written: Arc<Mutex<Vec<u8>>>,
    _requests: mpsc::Sender<Request>,
}

/// An actor on an NCP that went through reset and EZSP v13 negotiation.
async fn running() -> Running {
    let (to_ncp, incoming) = mpsc::unbounded_channel();
    let rstack = AshFrame::RstAck {
        version: 2,
        reset_code: 0x0b,
    };
    to_ncp.send(encode(&rstack).unwrap()).unwrap();
    to_ncp
        .send(ash_data(0, 1, vec![0, 0x80, 0x00, 0x0d, 0x02, 0x40, 0x74]))
        .unwrap();
    let version = vec![1, 0x80, 0x01, 0x00, 0x00, 0x0d, 0x02, 0x40, 0x74];
    to_ncp.send(ash_data(1, 2, version)).unwrap();
    let (reads, written) = (Arc::default(), Arc::default());
    let transport = ChannelTransport {
        incoming,
        reads: Arc::clone(&reads),
        written: Arc::clone(&written),
    };
    let ncp = Ncp::connect(transport).await.unwrap();
    let (requests_tx, requests_rx) = mpsc::channel(8);
    let (events_tx, events) = mpsc::channel(8);
    tokio::spawn(actor(ncp, vec![], requests_rx, events_tx));
    Running {
        to_ncp,
        events,
        reads,
        written,
        _requests: requests_tx,
    }
}

#[tokio::test]
async fn an_idle_actor_does_not_wake_up() {
    let r = running().await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let before = r.reads.load(Ordering::Relaxed);
    // a 20 ms poll loop would read ~10 times here
    tokio::time::sleep(Duration::from_millis(200)).await;
    let idle_reads = r.reads.load(Ordering::Relaxed) - before;
    assert!(idle_reads <= 1, "{idle_reads} reads while idle");
}

#[tokio::test]
async fn a_callback_wakes_the_idle_actor_and_is_acknowledged() {
    let mut r = running().await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    let before = r.written.lock().len();
    // stackStatusHandler(EMBER_NETWORK_DOWN)
    r.to_ncp
        .send(ash_data(2, 2, vec![0x40, 0x90, 0x01, 0x19, 0x00, 0x91]))
        .unwrap();
    let event = tokio::time::timeout(Duration::from_secs(1), r.events.recv())
        .await
        .expect("forwarded")
        .expect("open");
    assert!(matches!(event, AdapterEvent::NetworkDown), "{event:?}");
    assert!(
        r.written.lock().len() > before,
        "the frame must be acknowledged"
    );
}

#[tokio::test]
async fn a_closed_port_is_reported_once_and_stops_the_actor() {
    let Running {
        to_ncp,
        mut events,
        _requests,
        ..
    } = running().await;
    tokio::time::sleep(Duration::from_millis(50)).await;
    // the serial device / TCP connection goes away
    drop(to_ncp);
    let event = tokio::time::timeout(Duration::from_secs(1), events.recv())
        .await
        .expect("reported")
        .expect("open");
    assert!(
        matches!(&event, AdapterEvent::Disconnected { reason } if reason.contains("closed")),
        "{event:?}"
    );
    let after = tokio::time::timeout(Duration::from_secs(2), events.recv())
        .await
        .expect("the actor stopped");
    assert!(after.is_none(), "nothing after the disconnect: {after:?}");
}
