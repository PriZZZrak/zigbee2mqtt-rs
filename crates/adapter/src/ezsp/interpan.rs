//! zigbee-herdsman's ember adapter for Touchlink: inter-PAN frames are whole MAC frames sent with
//! `sendRawMessage` on a channel set with `setLogicalAndRadioChannel`, and received through
//! `macFilterMatchMessageHandler`.

use std::time::Duration;

use anyhow::{Result, bail};
use rsezsp::SlStatus;

use super::{EzspAdapter, Request};
use crate::{AdapterEvent, BROADCAST_RX_ON_WHEN_IDLE, TOUCHLINK_PROFILE};
use protocol::types::Ieee;

/// herdsman `checkInterpanLock`'s text.
pub(super) const LOCKED: &str = "[INTERPAN MODE] Cannot execute non-InterPAN commands.";

/// herdsman `QUEUE_NETWORK_DOWN_DEFER_MSEC`: the adapter settles after the channel is restored.
const RESTORE_PAUSE: Duration = Duration::from_millis(1500);

/// The touchlink cluster, the only one herdsman passes on.
const TOUCHLINK_CLUSTER: u16 = 0x1000;

// MAC frame control: data frame, long source address, short or long destination
const MAC_FRAME_TYPE_DATA: u16 = 0x0001;
const MAC_FRAME_SOURCE_MODE_LONG: u16 = 0xc000;
const SHORT_DEST_FRAME_CONTROL: u16 = MAC_FRAME_TYPE_DATA | 0x0800 | MAC_FRAME_SOURCE_MODE_LONG;
const LONG_DEST_FRAME_CONTROL: u16 = MAC_FRAME_TYPE_DATA | 0x0c00 | MAC_FRAME_SOURCE_MODE_LONG;
const MAC_ACK_REQUIRED: u16 = 0x0020;
const INVALID_PAN_ID: u16 = 0xffff;
/// The stub NWK header of an inter-PAN frame.
const STUB_NWK_FRAME_CONTROL: u16 = 0x000b;
const STUB_NWK_SIZE: usize = 2;
// the stub APS header: frame control, (group,) cluster, profile
const INTERPAN_APS_FRAME_TYPE: u8 = 0x03;
const INTERPAN_APS_FRAME_DELIVERY_MODE_MASK: u8 = 0x0c;
const INTERPAN_APS_FRAME_SECURITY: u8 = 0x20;
const INTERPAN_APS_UNICAST_BROADCAST_SIZE: usize = 5;
const INTERPAN_APS_MULTICAST_SIZE: usize = 7;
/// `EmberInterpanMessageType`
const UNICAST: u8 = 0x00;
const BROADCAST: u8 = 0x08;
const MULTICAST: u8 = 0x0c;
/// `EmberTransmitPriority.NORMAL`
const PRIORITY_NORMAL: u8 = 1;

/// Where an inter-PAN frame goes.
#[derive(Clone, Copy)]
enum To {
    Device(Ieee),
    /// herdsman `BroadcastAddress.SLEEPY` (0xfffd)
    Everyone,
}

/// The MAC frame of an inter-PAN ZCL frame from this coordinator (`pan`, `eui64`), as herdsman
/// writes it.
fn mac_frame(pan: u16, eui64: Ieee, to: To, cluster: u16, zcl: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    let (frame_control, aps_type) = match to {
        To::Device(_) => (LONG_DEST_FRAME_CONTROL | MAC_ACK_REQUIRED, UNICAST),
        To::Everyone => (SHORT_DEST_FRAME_CONTROL, BROADCAST),
    };
    out.extend_from_slice(&frame_control.to_le_bytes());
    out.push(0); // sequence: the stack sets it
    out.extend_from_slice(&INVALID_PAN_ID.to_le_bytes());
    match to {
        To::Device(ieee) => out.extend_from_slice(&ieee.0.to_le_bytes()),
        To::Everyone => out.extend_from_slice(&BROADCAST_RX_ON_WHEN_IDLE.to_le_bytes()),
    }
    out.extend_from_slice(&pan.to_le_bytes());
    out.extend_from_slice(&eui64.0.to_le_bytes());
    out.extend_from_slice(&STUB_NWK_FRAME_CONTROL.to_le_bytes());
    out.push(aps_type | INTERPAN_APS_FRAME_TYPE);
    out.extend_from_slice(&cluster.to_le_bytes());
    out.extend_from_slice(&TOUCHLINK_PROFILE.to_le_bytes());
    out.extend_from_slice(zcl);
    out
}

/// herdsman `ezspMacFilterMatchMessageHandler`: the touchlink frame in a MAC frame, else `None`
/// (logged).
pub(super) fn incoming(mac: &[u8], lqi: u8) -> Option<AdapterEvent> {
    let mut r = Bytes(mac);
    let frame_control = r.u16()? & !MAC_ACK_REQUIRED;
    r.take(1)?; // sequence
    r.take(2)?; // destination PAN
    match frame_control {
        LONG_DEST_FRAME_CONTROL => r.take(8)?,
        SHORT_DEST_FRAME_CONTROL => r.take(2)?,
        _ => return invalid("macFrameControl", frame_control),
    };
    let _source_pan = r.u16()?;
    let source = Ieee(u64::from_le_bytes(r.take(8)?.try_into().ok()?));
    if r.0.len() < STUB_NWK_SIZE + INTERPAN_APS_UNICAST_BROADCAST_SIZE {
        return invalid("length", r.0.len());
    }
    let nwk_frame_control = r.u16()?;
    if nwk_frame_control != STUB_NWK_FRAME_CONTROL {
        return invalid("nwkFrameControl", nwk_frame_control);
    }
    let aps_frame_control = r.u8()?;
    let mode = aps_frame_control & INTERPAN_APS_FRAME_DELIVERY_MODE_MASK;
    if aps_frame_control & !INTERPAN_APS_FRAME_DELIVERY_MODE_MASK & !INTERPAN_APS_FRAME_SECURITY
        != INTERPAN_APS_FRAME_TYPE
    {
        return invalid("apsFrameControl", aps_frame_control);
    }
    // the APS header from its frame control on
    let aps_len = r.0.len() + 1;
    match mode {
        UNICAST | BROADCAST if aps_len >= INTERPAN_APS_UNICAST_BROADCAST_SIZE => {}
        MULTICAST if aps_len >= INTERPAN_APS_MULTICAST_SIZE => {
            r.u16()?; // group
        }
        UNICAST | BROADCAST | MULTICAST => return invalid("length", aps_len),
        _ => return invalid("messageType", mode),
    }
    let cluster = r.u16()?;
    let profile = r.u16()?;
    (profile == TOUCHLINK_PROFILE && cluster == TOUCHLINK_CLUSTER).then(|| AdapterEvent::InterPan {
        source,
        cluster,
        lqi,
        data: r.0.to_vec(),
    })
}

fn invalid<T: std::fmt::Display>(what: &str, value: T) -> Option<AdapterEvent> {
    tracing::debug!("ezspMacFilterMatchMessageHandler INVALID InterPAN {what} '{value}'.");
    None
}

/// Little endian reads that end in `None`.
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (head, rest) = self.0.split_at_checked(n)?;
        self.0 = rest;
        Some(head)
    }

    fn u8(&mut self) -> Option<u8> {
        Some(self.take(1)?[0])
    }

    fn u16(&mut self) -> Option<u16> {
        Some(u16::from_le_bytes(self.take(2)?.try_into().ok()?))
    }
}

impl EzspAdapter {
    /// herdsman `setChannelInterPAN`: locks the adapter, then moves the radio.
    pub(super) async fn set_channel_inter_pan(&self, channel: u8) -> Result<()> {
        self.inter_pan.set(true);
        let status = self.set_channel(channel).await?;
        if !status.is_ok() {
            self.inter_pan.set(false);
            bail!("Failed to set InterPAN channel to '{channel}' with status={status}.");
        }
        Ok(())
    }

    /// herdsman `restoreChannelInterPAN`: back to the network's channel; unlocked after a pause.
    pub(super) async fn restore_channel_inter_pan(&self) -> Result<()> {
        let channel = self.info.channel;
        let status = self.set_channel(channel).await?;
        if !status.is_ok() {
            bail!("Failed to restore InterPAN channel to '{channel}' with status={status}.");
        }
        tokio::time::sleep(RESTORE_PAUSE).await;
        self.inter_pan.set(false);
        Ok(())
    }

    /// herdsman `sendZclFrameInterPANToIeeeAddr`.
    pub(super) async fn send_inter_pan_unicast(
        &self,
        to: Ieee,
        cluster: u16,
        zcl: &[u8],
    ) -> Result<()> {
        let status = self.send_raw(To::Device(to), cluster, zcl).await?;
        if !status.is_ok() {
            bail!("~x~> [ZCL TOUCHLINK to={to}] Failed to send with status={status}.");
        }
        Ok(())
    }

    /// herdsman `sendZclFrameInterPANBroadcast` up to the response wait.
    pub(super) async fn send_inter_pan_broadcast(&self, cluster: u16, zcl: &[u8]) -> Result<()> {
        let status = self.send_raw(To::Everyone, cluster, zcl).await?;
        if !status.is_ok() {
            bail!("~x~> [ZCL TOUCHLINK BROADCAST] Failed to send with status={status}.");
        }
        Ok(())
    }

    async fn set_channel(&self, channel: u8) -> Result<SlStatus> {
        (self.request(|reply| Request::SetChannel { channel, reply })).await
    }

    async fn send_raw(&self, to: To, cluster: u16, zcl: &[u8]) -> Result<SlStatus> {
        let message = mac_frame(self.info.pan_id, self.info.ieee, to, cluster, zcl);
        tracing::debug!("~~~> [ZCL TOUCHLINK] {}", hex::encode(&message));
        let priority = PRIORITY_NORMAL;
        (self.request(|reply| Request::SendRaw {
            message,
            priority,
            reply,
        }))
        .await
    }
}

#[cfg(test)]
mod tests;
