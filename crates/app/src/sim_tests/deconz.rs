//! End to end on a simulated ConBee II (deCONZ firmware 0x26780700).

use zigbee_primitives::Ieee as SimIeee;
use zigbee_sim::SimDevice;
use zigbee_zcl::Value;

use super::configured;
use crate::test_support::{interviewed, on_adapter};
use adapter::test_support::deconz::{network, simulator, start};
use adapter::test_support::{temp_dir, wait_for};
use protocol::types::Ieee;

const PLUG: u64 = 0x0012_4b00_0000_0001;

/// The announce of a plug that joined while joining was open is a joined device (the firmware
/// reports joins no other way); the controller interviews and configures it over APS frames, and
/// a `set` reaches it and its report comes back.
#[tokio::test]
async fn device_joins_is_interviewed_and_switched() {
    let dir = temp_dir("deconz-join");
    let sim = simulator(vec![SimDevice::plug(SimIeee(PLUG))]).await;
    for attribute in [0x0508, 0x0600, 0x0601, 0x0602, 0x0603] {
        sim.set_attribute(SimIeee(PLUG), 1, 0x0b04, attribute, Value::u16(1));
    }
    let (adapter, events) = start(&sim, network(), &dir.join("coordinator_backup.json")).await;
    let c = on_adapter(Box::new(adapter), events, &dir);
    c.zigbee().permit_join(60, None).await.unwrap();
    assert!(sim.snapshot().permit_join);

    let plug = Ieee(PLUG);
    let record = interviewed(&c, plug).await;
    assert_eq!(record.model_id.as_deref(), Some("SIM-PLUG1"));
    assert_eq!(record.ep_list, vec![1]);
    configured(&c, plug).await;
    c.zigbee().permit_join(0, None).await.unwrap();
    assert!(!sim.snapshot().permit_join);

    let on = serde_json::Map::from_iter([("state".to_string(), serde_json::json!("ON"))]);
    c.set_on(plug, None, on).await.unwrap();
    let state = wait_for(5, || {
        let s = c.state(plug);
        (s.get("state") == Some(&serde_json::json!("ON"))).then_some(s)
    })
    .await;
    assert!(state.is_some(), "the plug is on: {:?}", c.state(plug));
    let _ = std::fs::remove_dir_all(dir);
}
