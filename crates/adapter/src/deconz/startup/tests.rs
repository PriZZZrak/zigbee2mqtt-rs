//! herdsman `isNetworkConfigurationValid`, case by case.

use super::*;
use crate::StackBackup;

fn config() -> NetworkConfig {
    NetworkConfig {
        pan_id: 0x1a62,
        ext_pan_id: [0xdd, 0xdd, 0xdd, 0xdd, 0xdd, 0xdd, 0xdd, 0x01],
        network_key: [7; 16],
        channel: 20,
    }
}

const MAC: u64 = 0x0021_2eff_ff01_0203;

/// A stick running the configured network.
fn running() -> Params {
    Params {
        device_state: net_state::CONNECTED | device_state::REQUEST_FREE,
        mac: MAC,
        tc_address: MAC,
        pan_id: 0x1a62,
        ext_pan_id: 0xdddd_dddd_dddd_dd01,
        channel: 20,
        network_key: [7; 16],
        nwk_update_id: 3,
        frame_counter: 100,
        endpoint_0: Some(ENDPOINT_0.to_vec()),
        endpoint_1: Some(ENDPOINT_1.to_vec()),
    }
}

fn backup(mac: u64, nwk_update_id: u8) -> CoordinatorBackup {
    let c = config();
    CoordinatorBackup {
        pan_id: c.pan_id,
        extended_pan_id: c.ext_pan_id,
        channel: c.channel,
        channel_mask: vec![c.channel],
        nwk_update_id,
        security_level: 5,
        network_key: c.network_key,
        network_key_sequence: 0,
        network_key_frame_counter: 5000,
        coordinator_ieee: mac.to_be_bytes(),
        stack: StackBackup::Other,
        devices: vec![],
    }
}

fn check(p: &Params, b: Option<&CoordinatorBackup>) -> (bool, bool, bool) {
    let v = validity(p, &config(), b);
    (v.valid, v.config_matches_backup, v.config_is_new_network)
}

#[test]
fn the_configured_network_is_valid() {
    assert_eq!(check(&running(), None), (true, false, false));
    let own = backup(MAC, 3);
    assert_eq!(check(&running(), Some(&own)), (true, true, false));
    // a backup of another network is ignored
    let other = CoordinatorBackup {
        pan_id: 0x9999,
        ..backup(0x1, 9)
    };
    assert_eq!(check(&running(), Some(&other)), (true, false, false));
}

#[test]
fn what_differs_from_the_configuration_is_rewritten() {
    type Change = fn(&mut Params);
    let cases: [(&str, Change); 7] = [
        ("trust center", |p| p.tc_address = 0),
        ("endpoint 0", |p| p.endpoint_0 = None),
        ("endpoint 1", |p| p.endpoint_1 = Some(vec![1])),
        ("offline", |p| p.device_state = net_state::OFFLINE),
        ("channel", |p| p.channel = 11),
        ("PAN ID", |p| p.pan_id = 1),
        ("network key", |p| p.network_key = [1; 16]),
    ];
    for (what, change) in cases {
        let mut p = running();
        change(&mut p);
        assert_eq!(check(&p, None), (false, false, false), "{what}");
    }
}

/// `configIsNewNetwork`: another extended PAN ID, or a matching backup of another stick
/// (whose frame counter is then taken); an older network update ID only takes the backup's.
#[test]
fn another_network_is_a_new_one() {
    let mut p = running();
    p.ext_pan_id = 0x1234;
    assert_eq!(check(&p, None), (false, false, true));

    let other_stick = backup(0x0021_2eff_ff09_0909, 3);
    assert_eq!(check(&running(), Some(&other_stick)), (false, true, true));

    let newer = backup(MAC, 4);
    assert_eq!(check(&running(), Some(&newer)), (false, true, false));
}
