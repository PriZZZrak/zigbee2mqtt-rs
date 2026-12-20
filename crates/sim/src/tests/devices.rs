//! Devices with behavior of their own: hooks, Tuya datapoints, IAS zones and OTA.

use zigbee_zcl::{attr, cluster_id, response, status};

use super::*;
use crate::{Answer, SimEndpoint, TuyaValue};

const OWN: u16 = 0xFC11;
const TUYA: u16 = 0xEF00;

/// A test answers a manufacturer's command, changes an attribute, and leaves the rest alone.
#[tokio::test(start_paused = true)]
async fn a_hook_answers_the_commands_of_a_cluster() {
    let endpoint = SimEndpoint::new(1, 0x0051).server(OWN, [(1, Value::u8(0))]);
    let device = SimDevice::router(A, vec![endpoint])
        .named("ACME", "X1")
        .on_command(OWN, |command, attributes| match command.command {
            0x01 => {
                attributes.insert(1, Value::u8(command.payload[0]));
                Some(Answer::default())
            }
            0x02 => Some(Answer {
                reply: vec![(0x0B, vec![1, 2])],
                ..Answer::default()
            }),
            _ => None,
        });
    let mut host = Host::new(vec![device]).await;
    host.bind(A, OWN).await;
    host.configure_reporting(A, OWN, (1, 0, 60), Value::u8(1))
        .await;
    host.seen.clear();
    assert_eq!(host.command(A, OWN, 0x01, &[9]).await, status::SUCCESS);
    assert_eq!(host.reports(), [(OWN, 1, Value::u8(9))]);
    let answer = host.request(A, OWN, 0x02, &[]).await;
    assert_eq!((answer.header.command, answer.payload), (0x0B, vec![1, 2]));
    assert_eq!(host.command(A, OWN, 0x03, &[]).await, status::UNSUP_COMMAND);
}

#[tokio::test(start_paused = true)]
async fn tuya_datapoints_are_written_and_reported() {
    let datapoints = [(1, TuyaValue::Bool(false)), (2, TuyaValue::Number(20))];
    let mut host = Host::new(vec![SimDevice::tuya(A, "_TZE200_test", datapoints)]).await;
    // datapoint 2, a number, 25; the sequence number comes first
    let write = [0, 1, 2, 2, 0, 4, 0, 0, 0, 25];
    let answer = host.request(A, TUYA, 0x00, &write).await;
    assert_eq!(answer.header.command, 0x01);
    assert_eq!(answer.payload[2..], write[2..]);
    assert_eq!(host.sim.datapoint(A, 2), Some(TuyaValue::Number(25)));

    host.seen.clear();
    host.sim.set_datapoint(A, 1, TuyaValue::Bool(true));
    host.run(ANSWER).await;
    let commands = host.commands();
    let (cluster, command, payload) = &commands[0];
    assert_eq!((*cluster, *command), (TUYA, 0x02));
    assert_eq!(payload[2..], [1, 1, 0, 1, 1]);
}

/// Writing the coordinator's address makes the zone ask for its enrollment; it notifies the
/// coordinator once that is done.
#[tokio::test(start_paused = true)]
async fn a_zone_enrolls_before_it_notifies() {
    const ZONE: u16 = cluster_id::IAS_ZONE;
    let mut host = Host::new(vec![SimDevice::contact_sensor(A)]).await;
    assert!(!host.sim.set_zone_status(A, 1), "not enrolled");
    let write = vec![(attr::ias_zone::IAS_CIE_ADDRESS, Value::Ieee(COORDINATOR))];
    host.global(A, ZONE, &Global::WriteAttributes(write)).await;
    let request = response::ias_zone::ZONE_ENROLL_REQUEST;
    assert_eq!(host.commands()[0].1, request);

    // enrolled as zone 23
    assert_eq!(host.command(A, ZONE, 0x00, &[0, 23]).await, 0);
    assert_eq!(host.sim.snapshot().ias_enrolled, [A]);
    host.seen.clear();
    assert!(host.sim.set_zone_status(A, 1));
    host.run(ANSWER).await;
    let notification = response::ias_zone::ZONE_STATUS_CHANGE_NOTIFICATION;
    assert_eq!(
        host.commands(),
        [(ZONE, notification, vec![1, 0, 0, 23, 0, 0])]
    );
}

/// An image notify starts a download: query, blocks, end, and the new version runs.
#[tokio::test(start_paused = true)]
async fn a_device_downloads_its_firmware() {
    const OTA: u16 = cluster_id::OTA_UPGRADE;
    const VERSION: u32 = 0x0200_0000;
    let mut host = Host::new(vec![SimDevice::plug(A)]).await;
    let image: Vec<u8> = (0..100).collect();
    let mut head = vec![0x34, 0x12, 1, 0];
    head.extend(VERSION.to_le_bytes());
    // the commands the server sends, each after the request of the device it answers
    let mut server = vec![(0x00, vec![0, 100])];
    let size = u32::try_from(image.len()).unwrap();
    server.push((0x02, [&[0], &head[..], &size.to_le_bytes()].concat()));
    for (n, block) in image.chunks(48).enumerate() {
        let offset = u32::try_from(n * 48).unwrap().to_le_bytes();
        let size = u8::try_from(block.len()).unwrap();
        let answer = [&[0], &head[..], &offset, &[size], block].concat();
        server.push((0x05, answer));
    }
    server.push((0x07, [&head[..], &[0; 8]].concat()));
    let mut asked = Vec::new();
    for (command, payload) in server {
        let seq = host.next_seq();
        let frame = Frame::cluster(Direction::ServerToClient, seq, command, payload);
        host.send(A, OTA, &frame);
        host.run(ANSWER).await;
        asked.extend(host.commands().into_iter().map(|(_, command, _)| command));
    }
    assert_eq!(asked, [0x01, 0x03, 0x03, 0x03, 0x06]);
    let (_, firmware) = host.sim.snapshot().firmware.remove(0);
    assert_eq!((firmware.file_version, firmware.image), (VERSION, image));
}
