//! End to end on a simulated EmberZNet 7.4.4 NCP (EZSP v13).

use crate::test_support::on_adapter;
use adapter::test_support::ezsp::{network, simulator, start};
use adapter::test_support::temp_dir;

/// herdsman `addInstallCode` on EmberZNet: the key made from the install code is imported as a
/// transient key.
#[tokio::test(start_paused = true)]
async fn device_with_install_code_joins() {
    let dir = temp_dir("install-code");
    let sim = simulator(vec![super::plug_with_install_code()]);
    let (adapter, events) = start(&sim, network(), &dir.join("coordinator_backup.json")).await;
    super::joins_with_its_install_code(&on_adapter(Box::new(adapter), events, &dir)).await;
    let _ = std::fs::remove_dir_all(dir);
}
