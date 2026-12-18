//! Door locks with vendor converters in their scripts: Heimgard HT-SLM-2's sound volume, Onesti's
//! easyCodeTouch raw actions (Nimly, easyCodeTouch_v1) and the raw lock state of Wyze WLCKG1.
//! Values from herdsman-converters' JavaScript.

use serde_json::json;

use super::*;

fn found(reg: &Registry, model_id: &str) -> (DeviceRecord, Arc<Definition>) {
    let dev = device(model_id);
    let def = reg.find_device(&dev).expect(model_id);
    (dev, def)
}

/// heimgard.fzLocal.slm_2_lock: `fz.lock` plus `volume` from soundVolume; tzLocal
/// slm_2_sound_volume writes attribute 36 as uint8 and publishes nothing.
#[test]
fn ht_slm_2_lock_and_volume() {
    let reg = registry();
    let (dev, def) = found(&reg, "HT-SLM-2");
    let report = msg(
        "closuresDoorLock",
        "readResponse",
        json!({"lockState": 1, "soundVolume": 2}),
    );
    assert_eq!(
        convert(&reg, &def, &dev, report),
        json!({"state": "LOCK", "lock_state": "locked", "sound_volume": "medium", "volume": "medium"})
    );
    let report = msg(
        "closuresDoorLock",
        "attributeReport",
        json!({"soundVolume": 0}),
    );
    assert_eq!(
        convert(&reg, &def, &dev, report),
        json!({"volume": "off", "sound_volume": "off"})
    );

    let result = set_with(
        &reg,
        &def,
        &dev,
        json!({}),
        json!({"volume": "high"}),
        "volume",
    )
    .unwrap();
    assert_eq!(result.state, data(json!({})));
    let (cluster, attribute, manufacturer) = write_of(&result.actions[0]);
    assert_eq!(cluster, "closuresDoorLock");
    assert_eq!((attribute.1, &attribute.2), (Some(0x20), &json!(3)));
    assert_eq!(manufacturer, None);
    assert!(
        set_with(
            &reg,
            &def,
            &dev,
            json!({}),
            json!({"volume": "loud"}),
            "volume"
        )
        .is_err(),
        "getFromLookup throws for a value outside the lookup"
    );
}

/// onesti.fzLocal.easycodetouch_action: `easyCodeTouchActions[(data[3] << 8) | data[4]]`,
/// nothing (a warning) for a code outside the table.
#[test]
fn easycodetouch_raw_actions() {
    let reg = registry();
    for model_id in [
        "easyCodeTouch_v1",
        "EasyFingerTouch",
        "NimlyPRO",
        "NimlyTouch",
    ] {
        let (dev, def) = found(&reg, model_id);
        let event = |raw: &[u8]| convert(&reg, &def, &dev, raw_msg("closuresDoorLock", raw));
        assert_eq!(
            event(&[0x09, 1, 0x20, 0, 0]),
            json!({"action": "keypad_lock"})
        );
        // the manual says 0x0001, the lock sends 0x0002
        assert_eq!(
            event(&[0x09, 1, 0x20, 0, 2]),
            json!({"action": "keypad_unlock"})
        );
        assert_eq!(
            event(&[0x09, 1, 0x20, 2, 9]),
            json!({"action": "key_unlock"})
        );
        assert_eq!(
            event(&[0x09, 1, 0x20, 2, 0x11]),
            json!({"action": "fingerprint_unlock"})
        );
        assert_eq!(
            event(&[0x09, 1, 0x20, 3, 0]),
            json!({"action": "rfid_lock"})
        );
        assert_eq!(
            event(&[0x09, 1, 0x20, 0xff, 0x0d]),
            json!({"action": "lock"})
        );
        assert_eq!(
            event(&[0x09, 1, 0x20, 0xff, 0x0e]),
            json!({"action": "zigbee_unlock"})
        );
        assert_eq!(event(&[0x09, 1, 0x20, 2, 2]), json!({}), "{model_id}");
    }
}

/// wyze fzLocal.wyzeLockRaw: the state from byte 80 of 85 byte frames, others (the 123 byte
/// heartbeats) ignored; a frame whose sequence (byte 3) is at most 49 behind the last is stale.
#[test]
fn wlckg1_raw_lock_state() {
    let reg = registry();
    let (dev, def) = found(&reg, "Ford");
    let frame = |len: usize, seq: u8, state: u8| {
        let mut raw = vec![0u8; len];
        raw[3] = seq;
        if len > 80 {
            raw[80] = state;
        }
        convert(&reg, &def, &dev, raw_msg("64512", &raw))
    };
    let locked = json!({"state": "LOCK", "lock_state": "locked"});
    let unlocked = json!({"state": "UNLOCK", "lock_state": "unlocked"});
    assert_eq!(frame(85, 10, 0b111), locked);
    assert_eq!(frame(85, 9, 0), json!({}), "older than the last");
    assert_eq!(frame(85, 10, 0), json!({}), "the same sequence");
    assert_eq!(frame(85, 11, 0b100), unlocked);
    assert_eq!(frame(85, 12, 1), json!({}), "neither locked nor unlocked");
    assert_eq!(frame(123, 13, 0), json!({}), "a heartbeat");
    // 13 - 200 wraps: 50 or more behind is a new round of the sequence, not a stale frame
    assert_eq!(frame(85, 200, 3), locked);
    assert_eq!(frame(85, 140, 0), unlocked);
}
