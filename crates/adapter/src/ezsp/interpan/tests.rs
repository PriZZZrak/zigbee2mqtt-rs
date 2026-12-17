//! The MAC frames of herdsman's ember adapter for Touchlink, byte by byte.

use super::*;
use crate::Adapter;
use crate::test_support::ezsp::{network, simulator, start};
use crate::test_support::temp_dir;

const PAN: u16 = 0x1a62;
const COORDINATOR: Ieee = Ieee(0x0102_0304_0506_0708);
const BULB: Ieee = Ieee(0x0017_8801_0000_00aa);
const SCAN_REQUEST: [u8; 9] = [0x11, 0x00, 0x00, 1, 2, 3, 4, 0x04, 0x12];

/// The MAC header after the destination: source PAN and EUI64, stub NWK, stub APS.
fn from_coordinator(aps: u8) -> Vec<u8> {
    let mut out = vec![0x62, 0x1a, 0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01];
    out.extend_from_slice(&[0x0b, 0x00, aps, 0x00, 0x10, 0x5e, 0xc0]);
    out
}

#[test]
fn a_unicast_has_a_long_destination_and_asks_for_an_ack() {
    let frame = mac_frame(PAN, COORDINATOR, To::Device(BULB), 0x1000, &SCAN_REQUEST);
    let mut expected = vec![0x21, 0xcc, 0x00, 0xff, 0xff];
    expected.extend_from_slice(&[0xaa, 0, 0, 0, 0x01, 0x88, 0x17, 0x00]);
    expected.extend(from_coordinator(0x03));
    expected.extend_from_slice(&SCAN_REQUEST);
    assert_eq!(frame, expected);
}

#[test]
fn a_broadcast_goes_to_every_device_with_its_receiver_on() {
    let frame = mac_frame(PAN, COORDINATOR, To::Everyone, 0x1000, &SCAN_REQUEST);
    let mut expected = vec![0x01, 0xc8, 0x00, 0xff, 0xff, 0xfd, 0xff];
    expected.extend(from_coordinator(0x0b));
    expected.extend_from_slice(&SCAN_REQUEST);
    assert_eq!(frame, expected);
}

/// A scan response of the bulb to the coordinator, `aps` its APS frame control (and group).
fn from_bulb(aps: &[u8], profile: u16) -> Vec<u8> {
    let mut mac = vec![0x21, 0xcc, 0x05, 0xff, 0xff];
    mac.extend_from_slice(&COORDINATOR.0.to_le_bytes());
    mac.extend_from_slice(&0x1234u16.to_le_bytes());
    mac.extend_from_slice(&BULB.0.to_le_bytes());
    mac.extend_from_slice(&[0x0b, 0x00]);
    mac.extend_from_slice(aps);
    mac.extend_from_slice(&[0x00, 0x10]);
    mac.extend_from_slice(&profile.to_le_bytes());
    mac.extend_from_slice(&[0x19, 0x00, 0x01, 1, 2, 3, 4]);
    mac
}

#[test]
fn a_touchlink_frame_comes_in_with_its_source() {
    for aps in [&[0x03][..], &[0x0b], &[0x0f, 0x34, 0x12], &[0x23]] {
        let event = incoming(&from_bulb(aps, TOUCHLINK_PROFILE), 180);
        let Some(AdapterEvent::InterPan {
            source,
            cluster,
            lqi,
            data,
        }) = event
        else {
            panic!("{aps:?}: {event:?}");
        };
        assert_eq!((source, cluster, lqi), (BULB, 0x1000, 180));
        assert_eq!(data, [0x19, 0x00, 0x01, 1, 2, 3, 4]);
    }
}

#[test]
fn other_frames_are_dropped() {
    // another profile
    assert!(incoming(&from_bulb(&[0x03], 0x0104), 180).is_none());
    // not inter-PAN APS
    assert!(incoming(&from_bulb(&[0x00], TOUCHLINK_PROFILE), 180).is_none());
    // a short source address
    let mut short_source = from_bulb(&[0x03], TOUCHLINK_PROFILE);
    short_source[1] = 0x8c;
    assert!(incoming(&short_source, 180).is_none());
    // another NWK header
    let mut nwk = from_bulb(&[0x03], TOUCHLINK_PROFILE);
    nwk[23] = 0x08;
    assert!(incoming(&nwk, 180).is_none());
    // truncated anywhere
    let whole = from_bulb(&[0x03], TOUCHLINK_PROFILE);
    for len in 0..30 {
        assert!(incoming(&whole[..len], 180).is_none(), "{len} bytes");
    }
}

/// herdsman `checkInterpanLock`: while the radio is on a Touchlink channel, frames to the
/// network and permit join are refused.
#[tokio::test]
async fn the_network_waits_for_the_channel_to_be_restored() {
    let sim = simulator(vec![]);
    let dir = temp_dir("ezsp-interpan-lock");
    let (adapter, _events) = start(&sim, network(), &dir.join("coordinator_backup.json")).await;
    adapter.inter_pan.set(true);

    let err = Adapter::permit_join(&adapter, 10, crate::JoinScope::Network).await;
    assert_eq!(err.unwrap_err().to_string(), LOCKED);
    let unicast = crate::Unicast {
        nwk: 0x1234,
        profile: 0x0104,
        cluster: 6,
        src_endpoint: 1,
        dst_endpoint: 1,
        payload: &[0x01, 0x00, 0x01],
        expects_response: true,
        disable_recovery: false,
    };
    let err = Adapter::send_unicast(&adapter, unicast).await;
    assert_eq!(err.unwrap_err().to_string(), LOCKED);

    adapter.inter_pan.set(false);
    Adapter::permit_join(&adapter, 0, crate::JoinScope::Network)
        .await
        .unwrap();
}
