//! The network scan behind zigbee2mqtt's network map: the neighbor (and routing) tables of the
//! coordinator and every router.

use std::collections::HashMap;
use std::time::Duration;

use anyhow::Result;

use super::Zigbee;
use protocol::types::{DeviceType, Ieee};
use protocol::zdo::{Neighbor, Route};

/// The tables read from one router / the coordinator.
pub struct Scan {
    pub ieee: Ieee,
    pub nwk: u16,
    pub neighbors: Option<Vec<Neighbor>>,
    pub routes: Option<Vec<Route>>,
}

/// The result of [`Zigbee::scan_network`].
pub struct NetworkScan {
    pub scans: Vec<Scan>,
    /// The tables (`lqi`, `routingTable`) that couldn't be read, by IEEE address.
    pub failed: HashMap<Ieee, Vec<&'static str>>,
}

impl Zigbee {
    /// Reads the neighbor (and with `with_routes` the routing) table of the coordinator and each
    /// enabled router, like zigbee2mqtt: one request at a time, a pause between devices, one retry.
    pub async fn scan_network(&self, with_routes: bool) -> NetworkScan {
        tracing::info!("Starting network scan (includeRoutes '{with_routes}')");
        let mut scan = NetworkScan {
            scans: vec![],
            failed: HashMap::new(),
        };
        let pause = self.pace().of(Duration::from_secs(1));
        for d in self.devices() {
            // zigbee2mqtt `d.type !== "GreenPower" && d.type !== "EndDevice"`
            if matches!(
                d.device_type,
                DeviceType::EndDevice | DeviceType::GreenPower
            ) || self.host().device_options(d.ieee_addr).disabled()
            {
                continue;
            }
            let name = self.display_name(&d);
            tokio::time::sleep(pause).await;
            let fails = scan.failed.entry(d.ieee_addr).or_default();
            let neighbors = match retry(pause, || self.lqi_table(d.nwk_addr)).await {
                Ok(n) => Some(n),
                Err(e) => {
                    tracing::error!("Failed to scan LQI table of '{name}': {e:#}");
                    fails.push("lqi");
                    None
                }
            };
            let routes = if with_routes {
                match retry(pause, || self.routing_table(d.nwk_addr)).await {
                    Ok(r) => Some(r),
                    Err(e) => {
                        tracing::error!("Failed to scan routing table of '{name}': {e:#}");
                        fails.push("routingTable");
                        None
                    }
                }
            } else {
                None
            };
            scan.scans.push(Scan {
                ieee: d.ieee_addr,
                nwk: d.nwk_addr,
                neighbors,
                routes,
            });
        }
        tracing::info!("Network scan finished");
        scan
    }
}

/// One retry after `pause` (zigbee2mqtt: a second).
async fn retry<T, E, F: Future<Output = Result<T, E>>>(
    pause: Duration,
    f: impl Fn() -> F,
) -> Result<T, E> {
    match f().await {
        Ok(v) => Ok(v),
        Err(_) => {
            tokio::time::sleep(pause).await;
            f().await
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::time::Duration;

    use crate::Zigbee;
    use crate::test_support::{TestHost, test_core};
    use devices::Payload;
    use protocol::types::Ieee;

    const COORDINATOR: Ieee = Ieee(0x0012_4b00_aaaa_aaaa);
    const ROUTER: Ieee = Ieee(0x54ef_4410_0011_1111);
    const DISABLED_ROUTER: Ieee = Ieee(0x54ef_4410_0033_3333);
    const END_DEVICE: Ieee = Ieee(0x0012_4b00_2222_2222);

    /// Without an adapter every table request fails, like routers that don't answer.
    fn core(name: &str) -> (Arc<Zigbee>, Arc<TestHost>) {
        let record = |id: u32, kind: &str, ieee: Ieee, nwk: u16| {
            serde_json::from_str(&format!(
                r#"{{"id":{id},"type":"{kind}","ieeeAddr":"{ieee}","nwkAddr":{nwk},"epList":[1],"endpoints":{{}},"interviewCompleted":true,"interviewState":"SUCCESSFUL","meta":{{}}}}"#
            ))
            .unwrap()
        };
        let (z, host) = test_core(
            &format!("scan-{name}"),
            &[
                record(1, "Coordinator", COORDINATOR, 0),
                record(2, "Router", ROUTER, 4660),
                record(3, "Router", DISABLED_ROUTER, 4661),
                record(4, "EndDevice", END_DEVICE, 22136),
            ],
        );
        host.set_options(DISABLED_ROUTER, Payload::new(), true);
        (z, host)
    }

    /// zigbee2mqtt's pacing: a second before each router, one retry a second after a failed
    /// table; the coordinator and the enabled routers are scanned, end devices and disabled
    /// devices aren't, and each table that failed twice is listed.
    #[tokio::test(start_paused = true)]
    async fn routers_are_scanned_one_by_one_with_a_retry() {
        let (z, _host) = core("routes");
        let start = tokio::time::Instant::now();
        let scan = z.scan_network(true).await;
        // per router: the pause, the LQI table's retry, the routing table's retry
        assert_eq!(start.elapsed(), Duration::from_secs(2 * 3));
        let scanned: Vec<Ieee> = scan.scans.iter().map(|s| s.ieee).collect();
        assert_eq!(scanned, [COORDINATOR, ROUTER]);
        assert!(
            scan.scans
                .iter()
                .all(|s| s.neighbors.is_none() && s.routes.is_none())
        );
        for ieee in [COORDINATOR, ROUTER] {
            assert_eq!(scan.failed[&ieee], ["lqi", "routingTable"], "{ieee}");
        }
        assert!(!scan.failed.contains_key(&END_DEVICE));
        assert!(!scan.failed.contains_key(&DISABLED_ROUTER));
    }

    /// Without routes only the neighbor table is read.
    #[tokio::test(start_paused = true)]
    async fn without_routes_only_the_neighbor_table_is_read() {
        let (z, _host) = core("no-routes");
        let start = tokio::time::Instant::now();
        let scan = z.scan_network(false).await;
        assert_eq!(start.elapsed(), Duration::from_secs(2 * 2));
        assert_eq!(scan.failed[&ROUTER], ["lqi"]);
        assert_eq!(scan.failed[&COORDINATOR], ["lqi"]);
    }
}
