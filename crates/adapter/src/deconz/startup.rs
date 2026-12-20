//! Bringing the network up (zigbee-herdsman deconz driver: `handleReadConfigurationStateEvent`,
//! `isNetworkConfigurationValid`, `reconfigureNetwork`): read the stack's parameters; if they
//! don't describe the configured network, take the network offline, write them (with the IEEE
//! address, frame counter and network update ID of a matching `coordinator_backup.json`) and
//! bring it back up. herdsman's deCONZ adapter never reports a new network (`reset`).

use std::time::Duration;

use anyhow::{Context, Result};
use zigbee_deconz::ids::{device_state, net_state, param};
use zigbee_deconz::{Address, ApsRequest};

use super::driver::Driver;
use crate::{BROADCAST_RX_ON_WHEN_IDLE, CoordinatorBackup, NetworkConfig};
use protocol::pace::Pace;

/// `STK_ENDPOINT`: the coordinator's simple descriptors, by index
const ENDPOINT: u8 = 0x13;
/// herdsman `fixParamEndpoint0`: index 0, endpoint 1, HA profile, device 0x0005, in clusters
/// basic, on/off, time, OTA, IAS ACE; out clusters power configuration, poll control, IAS
/// zone, IAS WD
pub(super) const ENDPOINT_0: [u8; 27] = [
    0x00, 0x01, 0x04, 0x01, 0x05, 0x00, 0x01, 0x05, 0x00, 0x00, 0x06, 0x00, 0x0a, 0x00, 0x19, 0x00,
    0x01, 0x05, 0x04, 0x01, 0x00, 0x20, 0x00, 0x00, 0x05, 0x02, 0x05,
];
/// herdsman `fixParamEndpoint1`: index 1, endpoint 242, Green Power profile, device 0x0064,
/// out cluster greenPower
pub(super) const ENDPOINT_1: [u8; 11] = [
    0x01, 0xf2, 0xe0, 0xa1, 0x64, 0x00, 0x01, 0x00, 0x01, 0x21, 0x00,
];
/// ZDO Mgmt_NWK_Update_req
const MGMT_NWK_UPDATE_REQUEST: u16 = 0x0038;
/// herdsman `PARAM.txRadius.DEFAULT_RADIUS`
pub(super) const DEFAULT_RADIUS: u8 = 30;
/// herdsman `PARAM.APS.MAX_SEND_TIMEOUT`
pub(super) const MAX_SEND_TIMEOUT: Duration = Duration::from_secs(60);

/// The stack's parameters (herdsman's `param*` fields).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct Params {
    pub device_state: u8,
    pub mac: u64,
    pub tc_address: u64,
    pub pan_id: u16,
    pub ext_pan_id: u64,
    pub channel: u8,
    pub network_key: [u8; 16],
    pub nwk_update_id: u8,
    pub frame_counter: u32,
    pub endpoint_0: Option<Vec<u8>>,
    pub endpoint_1: Option<Vec<u8>>,
}

fn le<const N: usize>(value: Option<Vec<u8>>, name: &str) -> Result<[u8; N]> {
    value
        .and_then(|v| v.get(..N).and_then(|b| <[u8; N]>::try_from(b).ok()))
        .with_context(|| format!("Failed to query firmware parameter {name}"))
}

/// herdsman `handleReadConfigurationStateEvent`: the parameters, read in herdsman's order.
pub(super) async fn read_params(driver: &Driver) -> Result<Params> {
    let device_state = driver.device_state().await?;
    let mac = le(driver.read(param::MAC_ADDRESS, &[]).await?, "MAC_ADDRESS")?;
    let tc = le(
        driver.read(param::TRUST_CENTER_ADDRESS, &[]).await?,
        "APS_TRUST_CENTER_ADDRESS",
    )?;
    let pan_id = le(driver.read(param::NWK_PANID, &[]).await?, "NWK_PANID")?;
    let ext_pan_id = le(
        driver.read(param::APS_EXTENDED_PANID, &[]).await?,
        "APS_USE_EXTENDED_PANID",
    )?;
    let [channel] = le(
        driver.read(param::CURRENT_CHANNEL, &[]).await?,
        "STK_CURRENT_CHANNEL",
    )?;
    // the value starts with the key index
    let key: [u8; 17] = le(
        driver.read(param::NETWORK_KEY, &[0]).await?,
        "STK_NETWORK_KEY",
    )?;
    let [nwk_update_id] = le(
        driver.read(param::NWK_UPDATE_ID, &[]).await?,
        "STK_NWK_UPDATE_ID",
    )?;
    // older firmware doesn't have these
    let frame_counter = driver.read(param::NWK_FRAME_COUNTER, &[]).await?;
    let endpoint_0 = driver.read(ENDPOINT, &[0]).await?;
    let endpoint_1 = driver.read(ENDPOINT, &[1]).await?;
    let mut network_key = [0; 16];
    network_key.copy_from_slice(key.get(1..).unwrap_or_default());
    Ok(Params {
        device_state,
        mac: u64::from_le_bytes(mac),
        tc_address: u64::from_le_bytes(tc),
        pan_id: u16::from_le_bytes(pan_id),
        ext_pan_id: u64::from_le_bytes(ext_pan_id),
        channel,
        network_key,
        nwk_update_id,
        frame_counter: le(frame_counter, "STK_FRAME_COUNTER").map_or(0, u32::from_le_bytes),
        endpoint_0,
        endpoint_1,
    })
}

/// What herdsman `isNetworkConfigurationValid` finds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Validity {
    pub valid: bool,
    /// the backup describes the configured network
    pub config_matches_backup: bool,
    /// the stack runs another network (or the backup is of another coordinator)
    pub config_is_new_network: bool,
}

/// herdsman `isNetworkConfigurationValid`
pub(super) fn validity(
    p: &Params,
    network: &NetworkConfig,
    backup: Option<&CoordinatorBackup>,
) -> Validity {
    let config_matches_backup = backup.is_some_and(|b| b.matches(network));
    let mut v = Validity {
        valid: false,
        config_matches_backup,
        config_is_new_network: false,
    };
    let config_ext_pan_id = u64::from_be_bytes(network.ext_pan_id);
    if p.mac != p.tc_address
        || p.endpoint_0.as_deref() != Some(&ENDPOINT_0[..])
        || p.endpoint_1.as_deref() != Some(&ENDPOINT_1[..])
        || p.device_state & device_state::NETWORK_MASK != net_state::CONNECTED
        || p.channel != network.channel
    {
        return v;
    }
    if config_ext_pan_id != 0 && config_ext_pan_id != p.ext_pan_id {
        v.config_is_new_network = true;
        return v;
    }
    if network.pan_id != p.pan_id || network.network_key != p.network_key {
        return v;
    }
    if let Some(b) = backup.filter(|_| config_matches_backup) {
        if u64::from_be_bytes(b.coordinator_ieee) != p.mac {
            v.config_is_new_network = true;
            return v;
        }
        if p.nwk_update_id < b.nwk_update_id {
            return v;
        }
    }
    v.valid = true;
    v
}

/// herdsman `reconfigureNetwork`: returns whether something was taken from the backup
/// (`restoredFromBackup`). `p` ends up describing the network that runs.
pub(super) async fn reconfigure(
    driver: &Driver,
    p: &mut Params,
    network: &NetworkConfig,
    backup: Option<&CoordinatorBackup>,
    v: Validity,
    zdo_seq: u8,
) -> Result<bool> {
    // a different channel: tell the network first
    if network.channel != p.channel {
        tracing::debug!("change channel from {} to {}", p.channel, network.channel);
        p.nwk_update_id = ((u16::from(p.nwk_update_id) + 1) % 255) as u8;
        p.channel = network.channel;
        if p.device_state & device_state::NETWORK_MASK == net_state::CONNECTED {
            driver
                .aps(change_channel(zdo_seq, p), MAX_SEND_TIMEOUT)
                .await
                .context("change channel")?;
        }
    }
    driver.change_network_state(net_state::OFFLINE).await?;

    let mut restored = false;
    let mut frame_counter = 0;
    if let Some(b) = backup.filter(|_| v.config_matches_backup) {
        let backup_mac = u64::from_be_bytes(b.coordinator_ieee);
        if backup_mac != p.mac {
            tracing::debug!(
                "Use mac address from backup 0x{backup_mac:016x}, replaces 0x{:016x}",
                p.mac
            );
            p.mac = backup_mac;
            restored = true;
            driver
                .write(param::MAC_ADDRESS, &backup_mac.to_le_bytes())
                .await?;
        }
        if v.config_is_new_network && p.frame_counter < b.network_key_frame_counter {
            tracing::debug!(
                "Use higher frame counter from backup {}",
                b.network_key_frame_counter
            );
            frame_counter = b.network_key_frame_counter.saturating_add(1000);
            restored = true;
        }
        if p.nwk_update_id < b.nwk_update_id {
            tracing::debug!("Use network update ID from backup {}", b.nwk_update_id);
            p.nwk_update_id = b.nwk_update_id;
            restored = true;
        }
    }
    if p.mac != p.tc_address {
        p.tc_address = p.mac;
        driver
            .write(param::TRUST_CENTER_ADDRESS, &p.tc_address.to_le_bytes())
            .await?;
    }
    if v.config_is_new_network && p.frame_counter < frame_counter {
        p.frame_counter = frame_counter;
        // older firmware doesn't support it
        let _ = driver
            .write(param::NWK_FRAME_COUNTER, &frame_counter.to_le_bytes())
            .await;
    }
    driver
        .write(param::NWK_UPDATE_ID, &[p.nwk_update_id])
        .await?;
    let mask = 1u32 << network.channel;
    driver
        .write(param::CHANNEL_MASK, &mask.to_le_bytes())
        .await?;
    p.pan_id = network.pan_id;
    driver
        .write(param::NWK_PANID, &network.pan_id.to_le_bytes())
        .await?;
    driver.write(param::USE_PREDEFINED_NWK_PANID, &[1]).await?;
    p.ext_pan_id = u64::from_be_bytes(network.ext_pan_id);
    driver
        .write(param::APS_EXTENDED_PANID, &p.ext_pan_id.to_le_bytes())
        .await?;
    p.network_key = network.network_key;
    let mut key = vec![0];
    key.extend_from_slice(&network.network_key);
    driver.write(param::NETWORK_KEY, &key).await?;
    if p.endpoint_0.as_deref() != Some(&ENDPOINT_0[..]) {
        p.endpoint_0 = Some(ENDPOINT_0.to_vec());
        driver.write(ENDPOINT, &ENDPOINT_0).await?;
    }
    if p.endpoint_1.as_deref() != Some(&ENDPOINT_1[..]) {
        p.endpoint_1 = Some(ENDPOINT_1.to_vec());
        driver.write(ENDPOINT, &ENDPOINT_1).await?;
    }
    // reconnecting stores the configuration in the firmware's NV memory
    driver.change_network_state(net_state::CONNECTED).await?;
    Ok(restored)
}

/// herdsman `sendChangeChannelRequest`: Mgmt_NWK_Update_req (scan duration 0xfe: change the
/// channel) to every device with its receiver on.
fn change_channel(zdo_seq: u8, p: &Params) -> ApsRequest {
    let mut asdu = vec![zdo_seq];
    asdu.extend_from_slice(&(1u32 << p.channel).to_le_bytes());
    asdu.extend_from_slice(&[0xfe, p.nwk_update_id]);
    ApsRequest {
        request_id: zdo_seq,
        destination: Address::Nwk(BROADCAST_RX_ON_WHEN_IDLE),
        destination_endpoint: Some(0),
        profile: 0,
        cluster: MGMT_NWK_UPDATE_REQUEST,
        source_endpoint: 0,
        asdu,
        tx_options: 0,
        radius: DEFAULT_RADIUS,
    }
}

/// Waits until the stack reports the network up (the firmware forms or joins it after
/// `CHANGE_NETWORK_STATE`); herdsman goes on right away, and its first requests fail meanwhile.
pub(super) async fn wait_connected(driver: &Driver, limit: Duration, pace: Pace) -> Result<()> {
    let deadline = tokio::time::Instant::now() + limit;
    loop {
        let state = driver.device_state().await?;
        if state & device_state::NETWORK_MASK == net_state::CONNECTED {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            anyhow::bail!("the network didn't come up (device state {state:#04x})");
        }
        tokio::time::sleep(pace.of(Duration::from_millis(200))).await;
    }
}

#[cfg(test)]
mod tests;
