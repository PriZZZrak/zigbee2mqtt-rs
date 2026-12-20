//! zigbee-herdsman 11.3.0 `Device.interviewInternal`: what is asked of a device, how often, and
//! which failures end its interview. Every answer is stored as it comes, so a failed interview
//! keeps what the device did say.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, anyhow, bail};

use super::apply_gen_basic;
use crate::Zigbee;
use crate::incoming::IAS_ZONE;
use crate::request::POLL_CTRL;
use devices::{ZclAction, ZclOptions};
use model::database::{Change, DeviceRecord};
use protocol::types::{DeviceType, Ieee};
use protocol::zcl::SendPolicy;
use protocol::zdo;

const GEN_BASIC: u16 = 0x0000;

/// herdsman `INTERVIEW_GENBASIC_ATTRIBUTES`, read one by one.
const GEN_BASIC_ATTRIBUTES: [&str; 9] = [
    "modelId",
    "manufacturerName",
    "powerSource",
    "zclVersion",
    "appVersion",
    "stackVersion",
    "hwVersion",
    "dateCode",
    "swBuildId",
];

/// The wait before the second read of `modelId` and `manufacturerName`, and what a Tuya end
/// device gets to settle (it leaves otherwise).
const PAUSE: Duration = Duration::from_secs(10);

/// herdsman `hasNodeDescriptor()`.
fn has_node_descriptor(d: &DeviceRecord) -> bool {
    d.manuf_id.is_some() && d.device_type != DeviceType::Unknown
}

/// Whether the record has a value of the genBasic `attribute`.
fn is_known(d: &DeviceRecord, attribute: &str) -> bool {
    let text = |v: &Option<String>| v.as_deref().is_some_and(|v| !v.is_empty());
    match attribute {
        "modelId" => text(&d.model_id),
        "manufacturerName" => text(&d.manuf_name),
        "powerSource" => text(&d.power_source) && d.power_source.as_deref() != Some("Unknown"),
        "zclVersion" => d.zcl_version.is_some(),
        "appVersion" => d.app_version.is_some(),
        "stackVersion" => d.stack_version.is_some(),
        "hwVersion" => d.hw_version.is_some(),
        "dateCode" => text(&d.date_code),
        "swBuildId" => text(&d.sw_build_id),
        _ => false,
    }
}

/// herdsman `updateActiveEndpoints`: new endpoints are added in order, those the device no
/// longer has are dropped, and the others keep their records. Endpoint 0, which some devices
/// list (TERNCY), isn't one.
fn set_endpoints(d: &mut DeviceRecord, mut active: Vec<u8>) {
    active.sort_unstable();
    for &id in active.iter().filter(|id| **id != 0) {
        d.add_endpoint(id);
    }
    d.ep_list.retain(|id| active.contains(id));
    d.endpoints.retain(|id, _| active.contains(id));
}

impl Zigbee {
    /// With `ignore_cache` (a requested interview) the device is asked again for what is known.
    pub(super) async fn interview_steps(
        self: &Arc<Self>,
        ieee: Ieee,
        ignore_cache: bool,
    ) -> Result<()> {
        let known = has_node_descriptor(&*self.device_snapshot(ieee)?);
        if (ignore_cache || !known) && self.ask_node_descriptor(ieee).await {
            return Ok(());
        }
        let device = self.device_snapshot(ieee)?;
        if !has_node_descriptor(&device) {
            bail!("Interview failed because can not get node descriptor ('{ieee}')");
        }
        if device.manuf_id == Some(4619) && device.device_type == DeviceType::EndDevice {
            tracing::debug!("Interview - Detected Tuya end device, waiting 10 seconds...");
            tokio::time::sleep(PAUSE).await;
        } else if matches!(device.manuf_id, Some(0 | 4098)) {
            // potentially a Tuya device, some of which fall asleep soon
            let read = self.read_gen_basic(ieee, 1, &["modelId", "manufacturerName"]);
            if let Err(e) = read.await {
                tracing::debug!(
                    "Interview - Tuya read modelID and manufacturerName failed ({e:#})"
                );
            }
        }

        let mut unread = GEN_BASIC_ATTRIBUTES.to_vec();
        let mut poll_control = vec![];
        for endpoint in self.ask_active_endpoints(ieee).await? {
            let clusters = self.ask_simple_descriptor(ieee, endpoint).await?;
            if clusters.contains(&GEN_BASIC) {
                self.ask_gen_basic(ieee, endpoint, &mut unread, ignore_cache)
                    .await?;
            }
            if clusters.contains(&IAS_ZONE) {
                self.enroll_ias_zone(ieee, endpoint).await?;
            }
            if clusters.contains(&POLL_CTRL) {
                poll_control.push(endpoint);
            }
        }
        self.bind_poll_control(ieee, &poll_control).await;
        Ok(())
    }

    /// Up to 6 attempts (the first one mostly fails). Returns whether the interview is complete
    /// because of the device's quirks.
    async fn ask_node_descriptor(&self, ieee: Ieee) -> bool {
        for attempt in 1..=6 {
            let Err(e) = self.update_node_descriptor(ieee).await else {
                return false;
            };
            if self.interview_quirks(ieee) {
                tracing::debug!(
                    "Interview - completed for device '{ieee}' because of quirks ('{e:#}')"
                );
                return true;
            }
            tracing::debug!(
                "Interview - node descriptor request failed for '{ieee}', attempt {attempt} ({e:#})"
            );
        }
        false
    }

    async fn update_node_descriptor(&self, ieee: Ieee) -> Result<()> {
        let nwk = self.device_snapshot(ieee)?.nwk_addr;
        let rsp = self
            .zdo_request(nwk, zdo::cluster::NODE_DESCRIPTOR_REQ, |seq| {
                zdo::node_descriptor_req(seq, nwk)
            })
            .await?;
        let node = zdo::parse_node_descriptor_rsp(&rsp)?;
        self.update_interviewed(ieee, |d| {
            d.device_type = node.device_type();
            d.manuf_id = Some(node.manufacturer_code);
        })
    }

    /// The device's endpoints; asked twice, since some devices miss the first request.
    async fn ask_active_endpoints(&self, ieee: Ieee) -> Result<Vec<u8>> {
        for attempt in 1..=2 {
            match self.update_active_endpoints(ieee).await {
                Ok(()) => return Ok(self.device_snapshot(ieee)?.ep_list.clone()),
                Err(e) => tracing::debug!(
                    "Interview - active endpoints request failed for '{ieee}', attempt {attempt} ({e:#})"
                ),
            }
        }
        bail!("Interview failed because can not get active endpoints ('{ieee}')")
    }

    async fn update_active_endpoints(&self, ieee: Ieee) -> Result<()> {
        let nwk = self.device_snapshot(ieee)?.nwk_addr;
        let rsp = self
            .zdo_request(nwk, zdo::cluster::ACTIVE_EP_REQ, |seq| {
                zdo::active_ep_req(seq, nwk)
            })
            .await?;
        let active = zdo::parse_active_ep_rsp(&rsp)?;
        self.update_interviewed(ieee, |d| set_endpoints(d, active))
    }

    /// Stores the endpoint's descriptor and returns its input clusters.
    async fn ask_simple_descriptor(&self, ieee: Ieee, endpoint: u8) -> Result<Vec<u16>> {
        let nwk = self.device_snapshot(ieee)?.nwk_addr;
        let rsp = self
            .zdo_request(nwk, zdo::cluster::SIMPLE_DESCRIPTOR_REQ, |seq| {
                zdo::simple_descriptor_req(seq, nwk, endpoint)
            })
            .await?;
        let descriptor = zdo::parse_simple_descriptor_rsp(&rsp)?;
        self.update_interviewed(ieee, |d| {
            let record = d.endpoint_mut(endpoint);
            record.prof_id = Some(descriptor.profile_id);
            record.dev_id = Some(descriptor.device_id);
            record
                .in_cluster_list
                .clone_from(&descriptor.input_clusters);
            record.out_cluster_list = descriptor.output_clusters;
        })?;
        Ok(descriptor.input_clusters)
    }

    /// Reads the `unread` attributes from `endpoint`, the known ones only with `ignore_cache`,
    /// and takes those it got off the list. A device that doesn't answer them is interviewed
    /// nevertheless: most aren't mandatory.
    async fn ask_gen_basic(
        self: &Arc<Self>,
        ieee: Ieee,
        endpoint: u8,
        unread: &mut Vec<&'static str>,
        ignore_cache: bool,
    ) -> Result<()> {
        for attribute in unread.clone() {
            if !ignore_cache && is_known(&*self.device_snapshot(ieee)?, attribute) {
                continue;
            }
            let mut read = self.read_gen_basic(ieee, endpoint, &[attribute]).await;
            // a device is identified by these two, and it may rejoin while it is interviewed
            if read.is_err() && matches!(attribute, "modelId" | "manufacturerName") {
                tracing::debug!(
                    "Interview - first {attribute} retrieval attempt failed, retrying after 10 seconds..."
                );
                tokio::time::sleep(PAUSE).await;
                read = self.read_gen_basic(ieee, endpoint, &[attribute]).await;
            }
            match read {
                Ok(()) => unread.retain(|a| *a != attribute),
                Err(e) => tracing::debug!(
                    "Interview - failed to read attribute '{attribute}' from endpoint '{endpoint}' ({e:#})"
                ),
            }
        }
        Ok(())
    }

    async fn read_gen_basic(
        self: &Arc<Self>,
        ieee: Ieee,
        endpoint: u8,
        attributes: &[&'static str],
    ) -> Result<()> {
        let read = ZclAction::read("genBasic", attributes.iter().copied()).endpoint(endpoint);
        let immediate = ZclOptions::send_policy(SendPolicy::Immediate);
        let values = self.execute_zcl(ieee, &read, &immediate).await?;
        self.update_interviewed(ieee, |d| apply_gen_basic(d, &values))
    }

    fn update_interviewed(&self, ieee: Ieee, f: impl FnOnce(&mut DeviceRecord)) -> Result<()> {
        self.update_device(ieee, Change::Volatile, f)
            .ok_or_else(|| anyhow!("device removed during interview"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// herdsman `updateActiveEndpoints`: sorted, without endpoint 0, a kept endpoint keeps its
    /// record and place, a disappeared one goes.
    #[test]
    fn active_endpoints_replace_the_known_ones() {
        let mut d = DeviceRecord::default();
        set_endpoints(&mut d, vec![3, 0, 1]);
        assert_eq!(d.ep_list, [1, 3]);
        d.endpoint_mut(3).dev_id = Some(0x0051);
        set_endpoints(&mut d, vec![2, 3]);
        assert_eq!(d.ep_list, [3, 2]);
        assert_eq!(d.endpoint(3).and_then(|e| e.dev_id), Some(0x0051));
        assert!(d.endpoint(1).is_none());
    }

    /// herdsman: `undefined`, an empty text and the power source `Unknown` are asked for again.
    #[test]
    fn unknown_gen_basic_values() {
        let d = DeviceRecord {
            model_id: Some(String::new()),
            manuf_name: Some("Sim".into()),
            power_source: Some("Unknown".into()),
            app_version: Some(0),
            ..Default::default()
        };
        let known = GEN_BASIC_ATTRIBUTES.map(|a| is_known(&d, a));
        assert_eq!(
            known,
            [false, true, false, false, true, false, false, false, false]
        );
    }
}
