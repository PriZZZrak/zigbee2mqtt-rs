//! Frames captured from a real Z-Stack coordinator.
//!
//! Hardware: Sonoff Zigbee 3.0 USB Dongle Plus (ZBDongle-P, CP210x, USB
//! `10c4:ea60`), Z-Stack 3.x.0 firmware 2.7.1.20250321 (product 1,
//! transport 2), coordinator `0x00124b0024c2d400`, at 115200 baud.
//!
//! The bytes are the complete MT frames as they arrived on the wire during
//! the `startup` example's bring-up, check byte included. When hardware
//! exposes a protocol problem, add its minimised capture here and fix the
//! implementation until this test passes again.

use zigbee_znp::ids::state;
use zigbee_znp::response::{DeviceInfo, NetworkInfo, Version};
use zigbee_znp::{Decoded, Decoder, Frame, Kind, Request};

/// `SYS_VERSION` response: Z-Stack 3.x.0, firmware 2.7.1.20250321.
const SYS_VERSION_FRAME: &[u8] = &[
    0xfe, 0x0a, 0x61, 0x02, 0x02, 0x01, 0x02, 0x07, 0x01, 0xd1, 0xfe, 0x34, 0x01, 0x00, 0x74,
];

/// `UTIL_GET_DEVICE_INFO` response: coordinator `0x00124b0024c2d400`,
/// state coordinator (`0x09`).
const DEVICE_INFO_FRAME: &[u8] = &[
    0xfe, 0x0e, 0x67, 0x00, 0x00, 0x00, 0xd4, 0xc2, 0x24, 0x00, 0x4b, 0x12, 0x00, 0x00, 0x00, 0x07,
    0x09, 0x00, 0x0c,
];

/// `ZDO_EXT_NWK_INFO` response: PAN `0x1a62`, channel 11, extended PAN
/// `0x00124b0024c2d400`, state coordinator (`0x09`).
const EXT_NWK_INFO_FRAME: &[u8] = &[
    0xfe, 0x18, 0x65, 0x50, 0x00, 0x00, 0x09, 0x62, 0x1a, 0x00, 0x00, 0x00, 0xd4, 0xc2, 0x24, 0x00,
    0x4b, 0x12, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0b, 0x3c,
];

fn decode(frame: &[u8]) -> Frame {
    let mut decoder = Decoder::new();
    match decoder.push(frame).as_slice() {
        [Decoded::Frame(frame)] => frame.clone(),
        other => panic!("expected one frame, got {other:?}"),
    }
}

#[test]
fn sys_version_decodes_as_captured() {
    let frame = decode(SYS_VERSION_FRAME);
    assert_eq!(frame.kind, Kind::Srsp);
    assert_eq!((frame.subsystem, frame.id), (1, 2));
    assert_eq!(
        frame.data,
        [0x02, 0x01, 0x02, 0x07, 0x01, 0xd1, 0xfe, 0x34, 0x01, 0x00]
    );

    let version = Version::parse(&frame.data).expect("parses");
    assert_eq!(version.transport, 2);
    assert_eq!(version.product, 1);
    assert_eq!(version.major, 2);
    assert_eq!(version.minor, 7);
    assert_eq!(version.maint, 1);
    assert_eq!(version.revision, Some(20_250_321));
    assert_eq!(version.firmware(), "2.7.1.20250321");
    assert!(version.is_supported());
    assert!(version.has_extended_nv());
}

#[test]
fn bringup_responses_decode_as_captured() {
    let device = decode(DEVICE_INFO_FRAME);
    assert_eq!(device.kind, Kind::Srsp);
    assert_eq!((device.subsystem, device.id), (7, 0));
    assert_eq!(
        device.data,
        [0x00, 0x00, 0xd4, 0xc2, 0x24, 0x00, 0x4b, 0x12, 0x00, 0x00, 0x00, 0x07, 0x09, 0x00]
    );
    assert_eq!(
        DeviceInfo::parse(&device.data).expect("parses"),
        DeviceInfo {
            ieee: 0x0012_4b00_24c2_d400,
            nwk: 0x0000,
            state: state::ZB_COORD,
        }
    );

    let network = decode(EXT_NWK_INFO_FRAME);
    assert_eq!(network.kind, Kind::Srsp);
    assert_eq!((network.subsystem, network.id), (5, 0x50));
    assert_eq!(
        NetworkInfo::parse(&network.data).expect("parses"),
        NetworkInfo {
            state: state::ZB_COORD,
            pan_id: 0x1a62,
            extended_pan_id: [0x00, 0x12, 0x4b, 0x00, 0x24, 0xc2, 0xd4, 0x00],
            channel: 11,
        }
    );
}

#[test]
fn requests_match_captured_frames() {
    let cases: [(&str, Request, &[u8]); 4] = [
        (
            "SYS_PING",
            Request::SysPing,
            &[0xfe, 0x00, 0x21, 0x01, 0x20],
        ),
        (
            "SYS_VERSION",
            Request::SysVersion,
            &[0xfe, 0x00, 0x21, 0x02, 0x23],
        ),
        (
            "UTIL_GET_DEVICE_INFO",
            Request::UtilGetDeviceInfo,
            &[0xfe, 0x00, 0x27, 0x00, 0x27],
        ),
        (
            "ZDO_EXT_NWK_INFO",
            Request::ZdoExtNwkInfo,
            &[0xfe, 0x00, 0x25, 0x50, 0x75],
        ),
    ];
    for (name, request, expected) in cases {
        let frame = request.encode().encode().expect("encodes");
        assert_eq!(frame, expected, "{name}");
    }
}
