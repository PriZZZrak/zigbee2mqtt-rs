//! Groups and scenes.

use zigbee_zcl::{attr, cluster_id, status};

use super::*;

const GROUPS: u16 = cluster_id::GROUPS;
const SCENES: u16 = cluster_id::SCENES;
const ON_OFF: u16 = cluster_id::ON_OFF;
const LEVEL: u16 = cluster_id::LEVEL_CONTROL;
/// Group 5 without a name, as an add group command sends it.
const GROUP_5: [u8; 3] = [5, 0, 0];

fn on_off(command: u8) -> Outgoing {
    to_device(
        ON_OFF,
        &Frame::cluster(Direction::ClientToServer, 1, command, Vec::new()),
    )
}

#[tokio::test(start_paused = true)]
async fn group_frames_reach_the_members_only() {
    let mut host = Host::new(vec![SimDevice::plug(A), SimDevice::plug(B)]).await;
    let added = host.request(A, GROUPS, 0x00, &GROUP_5).await;
    assert_eq!(added.payload, [status::SUCCESS, 5, 0]);
    let again = host.request(A, GROUPS, 0x00, &GROUP_5).await;
    assert_eq!(again.payload, [status::DUPLICATE_EXISTS, 5, 0]);
    assert_eq!(host.sim.snapshot().groups, [(A, 1, 5)]);

    host.seen.clear();
    let confirm = Confirm::None;
    host.connection
        .lock()
        .mesh
        .groupcast(5, on_off(0x01), confirm);
    host.run(ANSWER).await;
    assert_eq!(host.number(A, ON_OFF, 0), Some(1.0));
    assert_eq!(host.number(B, ON_OFF, 0), Some(0.0));
    // nobody answers a group frame
    assert!(host.seen.is_empty(), "{:?}", host.seen);

    // any group: 15 are free, it is in one
    let membership = host.request(A, GROUPS, 0x02, &[0]).await;
    assert_eq!(membership.payload, [15, 1, 5, 0]);
    let removed = host.request(A, GROUPS, 0x03, &[5, 0]).await;
    assert_eq!(removed.payload, [status::SUCCESS, 5, 0]);
    assert!(host.sim.snapshot().groups.is_empty());
}

/// A broadcast reaches everyone except the sleepy devices.
#[tokio::test(start_paused = true)]
async fn broadcasts_reach_the_devices_that_listen() {
    let mut sleepy = SimDevice::plug(B);
    (sleepy.router, sleepy.sleepy) = (false, true);
    let mut host = Host::new(vec![SimDevice::plug(A), sleepy]).await;
    let out = Outgoing {
        destination_endpoint: 0xFF,
        ..on_off(0x01)
    };
    (host.connection.lock().mesh).send(0xFFFD, out, Confirm::None);
    host.run(ANSWER).await;
    assert_eq!(host.number(A, ON_OFF, 0), Some(1.0));
    assert_eq!(host.number(B, ON_OFF, 0), Some(0.0));
    let sent = host.sim.snapshot().multicasts;
    assert_eq!(sent[0].0, Addressing::Broadcast(0xFFFD));
}

/// A scene brings back the state it was stored with, over the given time.
#[tokio::test(start_paused = true)]
async fn a_stored_scene_is_recalled() {
    let mut host = Host::new(vec![SimDevice::light(A)]).await;
    // a scene needs its group
    let refused = host.request(A, SCENES, 0x04, &[5, 0, 1]).await;
    assert_eq!(refused.payload[0], status::INVALID_FIELD);
    host.request(A, GROUPS, 0x00, &GROUP_5).await;

    host.command(A, LEVEL, 0x04, &[80, 0, 0]).await;
    let stored = host.request(A, SCENES, 0x04, &[5, 0, 1]).await;
    assert_eq!(stored.payload, [status::SUCCESS, 5, 0, 1]);
    host.command(A, LEVEL, 0x04, &[200, 0, 0]).await;
    host.command(A, ON_OFF, 0x00, &[]).await;

    // in 2 s
    assert_eq!(host.command(A, SCENES, 0x05, &[5, 0, 1, 20, 0]).await, 0);
    assert_eq!(host.number(A, ON_OFF, 0), Some(1.0));
    let level = attr::level_control::CURRENT_LEVEL;
    assert_ne!(host.number(A, LEVEL, level), Some(80.0));
    host.run(Duration::from_secs(2)).await;
    assert_eq!(host.number(A, LEVEL, level), Some(80.0));

    let missing = host.command(A, SCENES, 0x05, &[5, 0, 9]).await;
    assert_eq!(missing, status::NOT_FOUND);
    // leaving the group takes its scenes along
    host.request(A, GROUPS, 0x03, &[5, 0]).await;
    host.request(A, GROUPS, 0x00, &GROUP_5).await;
    let gone = host.request(A, SCENES, 0x06, &[5, 0]).await;
    assert_eq!(gone.payload, [status::SUCCESS, 16, 5, 0, 0]);
}

/// A remote bound to a group controls the members itself; the coordinator hears it when it is
/// in the group too.
#[tokio::test(start_paused = true)]
async fn a_remote_controls_the_group_it_is_bound_to() {
    let mut host = Host::new(vec![SimDevice::remote(A), SimDevice::plug(B)]).await;
    host.request(B, GROUPS, 0x00, &GROUP_5).await;
    host.bind_to(A, ON_OFF, BindTarget::Group(5)).await;
    host.seen.clear();
    assert_eq!(host.sim.send_command(A, 1, ON_OFF, 0x01, Vec::new()), 1);
    host.run(ANSWER).await;
    assert_eq!(host.number(B, ON_OFF, 0), Some(1.0));
    assert!(addressed(&host.seen, ON_OFF).is_empty());

    host.connection.lock().mesh.groups.push((5, 1));
    host.sim.send_command(A, 1, ON_OFF, 0x00, Vec::new());
    host.run(ANSWER).await;
    assert_eq!(host.number(B, ON_OFF, 0), Some(0.0));
    assert_eq!(addressed(&host.seen, ON_OFF), [Addressing::Group(5)]);
}
