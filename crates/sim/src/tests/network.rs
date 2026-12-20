//! Sleeping devices, routers, losing and finding the network, and what goes wrong.

use zigbee_zcl::cluster_id;

use super::*;
use crate::Fault;

const ON_OFF: u16 = cluster_id::ON_OFF;
const POLL_CONTROL: u16 = cluster_id::POLL_CONTROL;

fn read(seq: u8) -> Frame {
    global_frame(seq, &Global::ReadAttributes(vec![0]))
}

/// The parent keeps a frame for a sleeping device 7.68 s; then the sender hears it expired.
#[tokio::test(start_paused = true)]
async fn a_frame_for_a_sleeping_device_waits_or_expires() {
    let mut host = Host::new(vec![SimDevice::thermostat(A)]).await;
    host.sim.sleep(A);
    host.send(A, 0, &read(1));
    host.run(Duration::from_secs(7)).await;
    assert!(host.seen.is_empty(), "{:?}", host.seen);
    host.run(Duration::from_secs(1)).await;
    assert_eq!(host.deliveries(), [Delivery::Expired]);

    host.seen.clear();
    host.send(A, 0, &read(2));
    host.run(Duration::from_secs(5)).await;
    host.sim.wake(A);
    host.run(ANSWER).await;
    assert_eq!(host.deliveries(), [Delivery::Done]);
    assert_eq!(host.seen.iter().filter_map(answer_of).count(), 1);
}

/// A sleeping device asks its parent at its long poll interval.
#[tokio::test(start_paused = true)]
async fn a_long_poll_fetches_the_frame() {
    let mut trv = SimDevice::thermostat(A);
    trv.long_poll = Some(Duration::from_secs(3));
    let mut host = Host::new(vec![trv]).await;
    host.sim.sleep(A);
    host.run(Duration::from_secs(1)).await;
    host.send(A, 0, &read(1));
    host.run(Duration::from_millis(1900)).await;
    assert!(host.seen.is_empty(), "{:?}", host.seen);
    host.run(Duration::from_millis(200)).await;
    assert_eq!(host.deliveries(), [Delivery::Done]);
}

/// After a check-in the device listens as long as the coordinator's answer asks for.
#[tokio::test(start_paused = true)]
async fn a_check_in_response_keeps_the_device_awake() {
    let mut host = Host::new(vec![SimDevice::thermostat(A)]).await;
    host.sim.sleep(A);
    assert!(!host.sim.check_in(A), "not bound yet");
    host.sim.wake(A);
    host.bind(A, POLL_CONTROL).await;
    host.sim.sleep(A);
    host.seen.clear();

    assert!(host.sim.check_in(A));
    host.run(ANSWER).await;
    assert_eq!(host.commands(), [(POLL_CONTROL, 0x00, vec![])]);
    // fast poll for 10 s, in quarters
    let start = Frame::cluster(Direction::ClientToServer, 1, 0x00, vec![1, 40, 0]);
    host.send(A, POLL_CONTROL, &start);
    host.run(Duration::from_secs(9)).await;
    host.seen.clear();
    host.send(A, 0, &read(2));
    host.run(ANSWER).await;
    assert_eq!(host.deliveries(), [Delivery::Done]);
    host.run(Duration::from_secs(1)).await;
    host.seen.clear();
    host.send(A, 0, &read(3));
    host.run(ANSWER).await;
    assert!(host.seen.is_empty(), "asleep again: {:?}", host.seen);
}

#[tokio::test(start_paused = true)]
async fn a_device_without_power_is_gone_until_it_announces_itself() {
    let mut host = Host::new(vec![SimDevice::plug(A)]).await;
    host.sim.power_off(A);
    host.send(A, ON_OFF, &read(1));
    host.run(ANSWER).await;
    assert_eq!(host.deliveries(), [Delivery::NoAck]);
    assert_eq!(host.seen.len(), 1);

    host.seen.clear();
    host.sim.power_on(A);
    host.run(ANSWER).await;
    assert_eq!(
        addressed(&host.seen, 0x0013),
        [Addressing::Broadcast(0xFFFD)]
    );
}

/// Behind a router: a device joins through it once it is open, and is unreachable without it.
#[tokio::test(start_paused = true)]
async fn a_device_behind_a_router() {
    let child = SimDevice::thermostat(B).behind(A);
    let mut host = Host::new(vec![SimDevice::plug(A), child]).await;
    let joined = |h: &Host| h.sim.snapshot().joined.len();
    assert_eq!(joined(&host), 1, "only the coordinator is open");
    let open = Body::MgmtPermitJoiningReq {
        duration: 60,
        tc_significance: 1,
    };
    let answer = host.zdo(A, open).await;
    assert_eq!(answer, Some(Body::MgmtPermitJoiningRsp { status: 0 }));
    assert_eq!(host.sim.snapshot().open_routers, [A]);
    host.run(Duration::from_secs(1)).await;
    assert_eq!(joined(&host), 2);

    // the router's neighbors are the coordinator and the child
    let table = host.zdo(A, Body::MgmtLqiReq { start_index: 0 }).await;
    let Some(Body::MgmtLqiRsp { neighbors, .. }) = table else {
        panic!("{table:?}");
    };
    let seen: Vec<_> = neighbors.iter().map(|n| (n.ieee, n.depth)).collect();
    assert_eq!(seen, [(COORDINATOR, 0), (B, 2)]);

    host.sim.power_off(A);
    host.seen.clear();
    host.send(B, 0, &read(1));
    host.run(ANSWER).await;
    assert_eq!(host.deliveries(), [Delivery::NoAck]);
}

/// It keeps its bindings, but has a new network address.
#[tokio::test(start_paused = true)]
async fn a_device_rejoins_with_a_new_address() {
    let mut host = Host::new(vec![SimDevice::plug(A)]).await;
    host.bind(A, ON_OFF).await;
    let before = host.nwk(A);
    host.seen.clear();
    host.sim.rejoin(A);
    host.run(ANSWER).await;
    let after = host.nwk(A);
    assert_ne!(after, before);
    assert!(matches!(
        host.seen[0],
        MeshEvent::Joined { nwk, rejoin: true, .. } if nwk == after
    ));
    assert_eq!(host.sim.snapshot().bindings, [(A, 1, ON_OFF)]);
}

/// Each fault, once, then the device answers again.
#[tokio::test(start_paused = true)]
async fn faults_hit_the_frames_they_match() {
    let mut host = Host::new(vec![SimDevice::plug(A)]).await;
    let toggle = |seq| Frame::cluster(Direction::ClientToServer, seq, 0x02, Vec::new());

    host.sim.inject(Fault::Lost.to(A).cluster(ON_OFF));
    // another cluster doesn't use the fault up
    assert!(host.ask_within(ANSWER, A, 0, &read(1)).await.is_some());
    host.seen.clear();
    let lost = host.ask_within(ANSWER, A, ON_OFF, &toggle(2)).await;
    assert!(lost.is_none());
    assert_eq!(host.deliveries(), [Delivery::NoAck]);
    assert_eq!(host.number(A, ON_OFF, 0), Some(0.0));

    host.seen.clear();
    host.sim.inject(Fault::NoAnswer.to(A).command(0x02));
    let unanswered = host.ask_within(ANSWER, A, ON_OFF, &toggle(3)).await;
    assert!(unanswered.is_none());
    assert_eq!(host.deliveries(), [Delivery::Done]);
    assert_eq!(host.number(A, ON_OFF, 0), Some(1.0), "it acted on it");

    host.sim.inject(Fault::Delay(Duration::from_secs(5)).to(A));
    let late = host.ask_within(ANSWER, A, ON_OFF, &toggle(4)).await;
    assert!(late.is_none());
    host.seen.clear();
    host.run(Duration::from_secs(5)).await;
    assert_eq!(host.seen.iter().filter_map(answer_of).count(), 1);

    host.sim.inject(Fault::Status(0x86).to(A).after(1).times(2));
    let mut statuses = Vec::new();
    for _ in 0..4 {
        statuses.push(host.command(A, ON_OFF, 0x02, &[]).await);
    }
    assert_eq!(statuses, [0, 0x86, 0x86, 0]);
}
