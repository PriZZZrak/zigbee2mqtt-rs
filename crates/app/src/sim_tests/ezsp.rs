//! End to end on a simulated EmberZNet 7.4.4 NCP (EZSP v13).

use std::time::Duration;

use zigbee_primitives::Ieee as SimIeee;
use zigbee_sim::SimDevice;

use crate::test_support::{interviewed, on_adapter};
use adapter::test_support::ezsp::{network, simulator, start};
use adapter::test_support::temp_dir;
use protocol::types::Ieee;

/// Permit join imports the well-known transient key and allows joins (the simulator refuses
/// the join otherwise); the plug is interviewed. Closing removes the key again.
#[tokio::test]
async fn device_joins_and_is_interviewed() {
    const PLUG: u64 = 0x0012_4b00_0000_0001;
    const LATE: u64 = 0x0012_4b00_0000_0002;
    let dir = temp_dir("join");
    let sim = simulator(vec![SimDevice::plug(SimIeee(PLUG))]);
    let (adapter, events) = start(&sim, network(), &dir.join("coordinator_backup.json")).await;
    let c = on_adapter(Box::new(adapter), events, &dir);

    c.zigbee().permit_join(60, None).await.unwrap();
    assert!(sim.snapshot().permit_join);
    let record = interviewed(&c, Ieee(PLUG)).await;
    assert_eq!(record.model_id.as_deref(), Some("SIM-PLUG1"));
    assert_eq!(record.device_type, protocol::types::DeviceType::Router);

    c.zigbee().permit_join(0, None).await.unwrap();
    assert!(!sim.snapshot().permit_join);
    sim.add_device(SimDevice::plug(SimIeee(LATE)));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(
        !sim.snapshot().joined.iter().any(|(i, _)| i.0 == LATE),
        "joining closed"
    );
}

/// herdsman `addInstallCode` on EmberZNet: the key made from the install code is imported as a
/// transient key.
#[tokio::test]
async fn device_with_install_code_joins() {
    let dir = temp_dir("install-code");
    let sim = simulator(vec![super::plug_with_install_code()]);
    let (adapter, events) = start(&sim, network(), &dir.join("coordinator_backup.json")).await;
    super::joins_with_its_install_code(&on_adapter(Box::new(adapter), events, &dir)).await;
    let _ = std::fs::remove_dir_all(dir);
}
