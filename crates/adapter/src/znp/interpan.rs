//! zigbee-herdsman's zstack adapter for Touchlink: `AF_INTER_PAN_CTL` moves the radio to
//! another channel and registers endpoint 12 for inter-PAN frames, which go out as
//! `AF_DATA_REQUEST_EXT` to PAN 0xffff and come back as `AF_INCOMING_MSG_EXT` from an IEEE
//! address.

use std::sync::atomic::Ordering;
use std::time::Duration;

use anyhow::{Context, Result};
use zigbee_znp::Request;
use zigbee_znp::ids::addr_mode;

use super::{DEFAULT_RADIUS, ZnpAdapter};
use protocol::types::Ieee;

/// herdsman `checkInterpanLock`'s text.
pub(super) const LOCKED: &str = "Cannot execute command, in Inter-PAN mode";

/// The endpoint inter-PAN frames are sent from and proxied to (registered with the Touchlink
/// profile at startup).
const INTER_PAN_ENDPOINT: u8 = 12;
/// The destination endpoint of an inter-PAN frame.
const INTER_PAN_DESTINATION_ENDPOINT: u8 = 0xfe;
const INTER_PAN_PAN: u16 = 0xffff;
/// herdsman: the adapter needs this long after the restore, "otherwise stuff crashes".
const RESTORE_PAUSE: Duration = Duration::from_secs(3);

/// `AF_INTER_PAN_CTL` commands.
const INTER_PAN_CLEAR: u8 = 0;
const INTER_PAN_SET: u8 = 1;
const INTER_PAN_REGISTER: u8 = 2;

/// Where an inter-PAN frame goes.
#[derive(Clone, Copy)]
enum To {
    Device(Ieee),
    Everyone,
}

impl To {
    /// `dataRequestExtended`'s address mode and address.
    fn address(self) -> (u8, u64) {
        match self {
            Self::Device(ieee) => (addr_mode::IEEE, ieee.0),
            Self::Everyone => (addr_mode::SHORT, 0xffff),
        }
    }
}

impl ZnpAdapter {
    /// herdsman `setChannelInterPAN`: locks the adapter, moves the radio, and registers the
    /// inter-PAN endpoint the first time.
    pub(super) async fn set_channel_inter_pan(&self, channel: u8) -> Result<()> {
        self.inter_pan.set(true);
        self.inter_pan_ctl(INTER_PAN_SET, vec![channel]).await?;
        if !self.inter_pan_registered.load(Ordering::Relaxed) {
            (self.inter_pan_ctl(INTER_PAN_REGISTER, vec![INTER_PAN_ENDPOINT])).await?;
            self.inter_pan_registered.store(true, Ordering::Relaxed);
        }
        Ok(())
    }

    /// herdsman `restoreChannelInterPAN`: back to the network's channel; unlocked after a
    /// pause.
    pub(super) async fn restore_channel_inter_pan(&self) -> Result<()> {
        self.inter_pan_ctl(INTER_PAN_CLEAR, vec![]).await?;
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
        self.inter_pan_request(To::Device(to), cluster, zcl).await
    }

    /// herdsman `sendZclFrameInterPANBroadcast` up to the response wait.
    pub(super) async fn send_inter_pan_broadcast(&self, cluster: u16, zcl: &[u8]) -> Result<()> {
        self.inter_pan_request(To::Everyone, cluster, zcl).await
    }

    async fn inter_pan_ctl(&self, cmd: u8, data: Vec<u8>) -> Result<()> {
        (self.znp.request_ok(Request::AfInterPanCtl { cmd, data }))
            .await
            .context("AF - interPanCtl")?;
        Ok(())
    }

    /// herdsman `dataRequestExtended(.., 0xfe, 0xffff, 12, cluster, 30, data, 10000, false)`:
    /// the data confirm isn't waited for.
    async fn inter_pan_request(&self, to: To, cluster: u16, zcl: &[u8]) -> Result<()> {
        let (addr_mode, destination) = to.address();
        (self.znp)
            .request_ok(Request::AfDataRequestExt {
                addr_mode,
                destination,
                destination_endpoint: INTER_PAN_DESTINATION_ENDPOINT,
                destination_pan: INTER_PAN_PAN,
                source_endpoint: INTER_PAN_ENDPOINT,
                cluster,
                trans_id: self.next_trans_id(),
                options: 0,
                radius: DEFAULT_RADIUS,
                data: zcl.to_vec(),
            })
            .await
            .context("AF - dataRequestExt")?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
