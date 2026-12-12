//! A [`Bridge`] for tests, on a controller without an adapter.

use std::sync::Arc;

use super::Bridge;
use crate::bus::Bus;
use app::ota::Ota;
use app::test_support::{controller_in_with, test_dir};
use devices::Registry;
use model::tasks::Tasks;

/// A bridge on a controller without an adapter, in a fresh directory (`z2m-rs-<name>-<pid>`,
/// removed by the caller) holding `configuration.yaml` = `yaml` and an empty database.
pub(crate) fn test_bridge(name: &str, yaml: &str) -> (Arc<Bridge>, Arc<Bus>, std::path::PathBuf) {
    test_bridge_with(name, yaml, &[])
}

/// [`test_bridge`] with the database `records` (`database.db` lines).
pub(crate) fn test_bridge_with(
    name: &str,
    yaml: &str,
    records: &[serde_json::Value],
) -> (Arc<Bridge>, Arc<Bus>, std::path::PathBuf) {
    let dir = test_dir(name);
    bridge_in(dir, yaml, records, Registry::bundled_for_tests())
}

/// [`test_bridge_with`] whose definitions include the external ones of
/// `<dir>/external_converters`, which is missing at first.
pub(crate) fn test_bridge_external(
    name: &str,
    yaml: &str,
    records: &[serde_json::Value],
) -> (Arc<Bridge>, Arc<Bus>, std::path::PathBuf) {
    let dir = test_dir(name);
    let registry = Registry::bundled_with_external_for_tests(&dir.join("external_converters"));
    bridge_in(dir, yaml, records, registry)
}

fn bridge_in(
    dir: std::path::PathBuf,
    yaml: &str,
    records: &[serde_json::Value],
    registry: Registry,
) -> (Arc<Bridge>, Arc<Bus>, std::path::PathBuf) {
    let app = controller_in_with(&dir, yaml, records, registry);
    let (ota_extension, ota) = Ota::new(&dir);
    app::test_support::spawn_extension(&app, ota_extension);
    let bus = Arc::new(Bus::new());
    let schema = serde_json::json!({});
    let bridge = Bridge::new(app, bus.clone(), ota, schema, Tasks::new());
    (bridge, bus, dir)
}
