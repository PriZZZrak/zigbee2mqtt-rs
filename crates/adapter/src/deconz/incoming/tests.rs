//! Received frames as events (herdsman deconz `checkReceivedDataPayload`,
//! `parseGreenPowerDataIndication`).

use super::*;

fn ind(
    destination: Address,
    source: Address,
    profile: u16,
    cluster: u16,
    asdu: Vec<u8>,
) -> ApsIndication {
    ApsIndication {
        device_state: 0,
        destination,
        destination_endpoint: 1,
        source,
        source_endpoint: 1,
        profile,
        cluster,
        asdu,
        lqi: Some(180),
        rssi: Some(-60),
    }
}

fn message(e: &AdapterEvent) -> (u16, u16, bool, &[u8]) {
    let AdapterEvent::Message {
        sender,
        group,
        broadcast,
        data,
        ..
    } = e
    else {
        panic!("{e:?}");
    };
    (*sender, *group, *broadcast, data)
}

#[test]
fn zcl_frames_carry_their_group_and_broadcast() {
    let report = vec![0x18, 1, 0x0a];
    let to = |destination| {
        indication(
            ind(destination, Address::Nwk(0x1234), 0x0104, 6, report.clone()),
            false,
        )
    };
    let unicast = to(Address::Nwk(0));
    assert_eq!(message(&unicast[0]), (0x1234, 0, false, &report[..]));
    assert_eq!(
        message(&to(Address::Group(7))[0]),
        (0x1234, 7, true, &report[..])
    );
    assert_eq!(
        message(&to(Address::Nwk(0xfffd))[0]),
        (0x1234, 0, true, &report[..])
    );
    // both addresses of the source
    let both = Address::NwkIeee(0x4321, zigbee_primitives::Ieee(1));
    let events = indication(ind(Address::Nwk(0), both, 0x0104, 6, report.clone()), false);
    assert_eq!(message(&events[0]).0, 0x4321);
    // herdsman throws on a source with only its IEEE address
    let ieee_only = Address::Ieee(zigbee_primitives::Ieee(1));
    assert!(indication(ind(Address::Nwk(0), ieee_only, 0x0104, 6, report), false).is_empty());
}

/// A device announce is a joined device only while joining is open.
#[test]
fn an_announce_is_a_join_while_joining_is_open() {
    let announce = vec![0x80, 0x2b, 0x1a, 5, 4, 3, 2, 1, 0x88, 0x17, 0x00, 0x8e];
    let frame = || {
        ind(
            Address::Nwk(0xfffd),
            Address::Nwk(0x1a2b),
            0,
            zdo::cluster::DEVICE_ANNOUNCE,
            announce.clone(),
        )
    };
    let events = indication(frame(), true);
    assert!(matches!(
        events[0],
        AdapterEvent::DeviceJoined {
            nwk: 0x1a2b,
            ieee: Ieee(0x0017_8801_0203_0405)
        }
    ));
    assert_eq!(message(&events[1]), (0x1a2b, 0, false, &announce[..]));
    let events = indication(frame(), false);
    assert_eq!(events.len(), 1);
}

/// A data frame (protocol version 3, extended frame control), source ID 0x0155a1b2, security
/// level 2 (frame counter, 4 byte MIC), command 0x22 (toggle).
const TOGGLE: [u8; 16] = [
    0x8c, 0x10, 0xb2, 0xa1, 0x55, 0x01, 10, 0, 0, 0, 0x22, 0xaa, 0xbb, 0xcc, 0xdd, 0xee,
];

#[test]
fn green_power_frames_are_notifications() {
    let mut gp = GreenPower::default();
    // the payload is the one byte before the MIC
    let event = gp.indication(9, &TOGGLE).unwrap();
    let AdapterEvent::Message {
        sender,
        profile,
        cluster,
        src_endpoint,
        lqi,
        group,
        broadcast,
        data,
    } = event
    else {
        panic!("{event:?}");
    };
    assert_eq!(
        (
            sender,
            profile,
            cluster,
            src_endpoint,
            lqi,
            group,
            broadcast
        ),
        (0xa1b2, 0xa1e0, 0x0021, 242, 0xff, 0x0b84, true)
    );
    // options: extended frame control | frame control << 8
    assert_eq!(
        data,
        [
            1, 9, 0, 0x10, 0x8c, 0xb2, 0xa1, 0x55, 0x01, 10, 0, 0, 0, 0x22, 1, 0xaa
        ]
    );
    // the same frame again (another proxy) is dropped, the next one isn't
    assert!(gp.indication(10, &TOGGLE).is_none());
    let mut next = TOGGLE;
    next[6] = 11;
    assert!(gp.indication(11, &next).is_some());
}

#[test]
fn what_herdsman_drops_is_dropped() {
    let mut gp = GreenPower::default();
    let mut lped = TOGGLE;
    lped[1] = 0x11;
    assert!(gp.indication(1, &lped).is_none());
    let mut version = TOGGLE;
    version[0] = 0x88;
    assert!(gp.indication(1, &version).is_none());
    // no command
    assert!(gp.indication(1, &[0x0c, 0xb2, 0xa1, 0x55, 0x01]).is_none());
    // shorter than its MIC
    assert!(gp.indication(1, &TOGGLE[..12]).is_none());
}
