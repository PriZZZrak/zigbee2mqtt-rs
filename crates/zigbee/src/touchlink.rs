//! zigbee-herdsman's `Touchlink` (`controller/touchlink.ts`): scanning for devices that are
//! close to the coordinator, making one identify, and resetting one to factory new, with
//! inter-PAN frames on each channel in turn.
//!
//! One operation runs at a time ([`Session::start_touchlink`](super::session::Session)). The
//! radio moves to another channel for it, and the adapter refuses other frames until the
//! channel is restored: at the end of the operation, failed or not, or in [`Zigbee::stop`]
//! when the operation was cancelled.

use std::time::Duration;

use adapter::TOUCHLINK_CLUSTER;
use anyhow::Result;

use super::request::{inter_pan_frame, inter_pan_zcl};
use super::{CoreError, CoreResult, Link, Zigbee};
use protocol::types::Ieee;
use protocol::zcl::specific::ClusterCommand;
use protocol::zcl::specific::touchlink::{IdentifyRequest, ResetToFactoryNew, ScanRequest};

/// herdsman's `scanChannels`: the ZLL primary channels first.
const SCAN_CHANNELS: [u8; 16] = [
    11, 15, 20, 25, 12, 13, 14, 16, 17, 18, 19, 21, 22, 23, 24, 26,
];

/// How long a scan request waits for its response.
const SCAN_TIMEOUT: Duration = Duration::from_millis(500);

/// The pause between the identify request and the reset (the device flashes meanwhile).
const IDENTIFY_BEFORE_RESET: Duration = Duration::from_secs(2);

/// herdsman-converters' `ClusterHueTouchlink`: `manuSpecificPhilipsPairing` (the touchlink
/// cluster's ID with Signify's manufacturer code), command `hueResetRequest`.
const SIGNIFY: u16 = 0x100b;
const HUE_RESET_REQUEST: u8 = 0x00;
/// The pause after a Hue reset request ("try not to completely flood the airspace").
const HUE_RESET_PAUSE: Duration = Duration::from_secs(1);

/// A device that answered a Touchlink scan.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TouchlinkDevice {
    pub ieee: Ieee,
    pub channel: u8,
}

impl Zigbee {
    /// herdsman `Touchlink.scan`: every channel, the first device that answers on each.
    pub async fn touchlink_scan(&self) -> CoreResult<Vec<TouchlinkDevice>> {
        let link = self.start_touchlink()?;
        let found = self.scan_channels(link).await;
        self.end_touchlink(link, found).await
    }

    /// herdsman `Touchlink.identify`: the device `ieee` on `channel` identifies itself (a bulb
    /// flashes).
    pub async fn touchlink_identify(&self, ieee: Ieee, channel: u8) -> CoreResult<()> {
        let link = self.start_touchlink()?;
        let identified = self.identify(link, ieee, channel).await.map(drop);
        self.end_touchlink(link, identified).await
    }

    /// herdsman `Touchlink.factoryReset`: identifies the device `ieee` on `channel`, then
    /// resets it to factory new. `true` when the reset was sent.
    pub async fn touchlink_factory_reset(&self, ieee: Ieee, channel: u8) -> CoreResult<bool> {
        let link = self.start_touchlink()?;
        let reset = self.factory_reset(link, ieee, channel).await.map(|()| true);
        self.end_touchlink(link, reset).await
    }

    /// herdsman `Touchlink.factoryResetFirst`: resets the first device that answers a scan.
    /// `false` when none did (or each reset failed).
    pub async fn touchlink_factory_reset_first(&self) -> CoreResult<bool> {
        let link = self.start_touchlink()?;
        let done = self.factory_reset_first(link).await;
        self.end_touchlink(link, done).await
    }

    /// herdsman-converters' `philips_hue_factory_reset` action: broadcasts Signify's
    /// `hueResetRequest` for the bulbs with `serial_numbers` (the 6 hex digits printed on them,
    /// as numbers) on every channel, telling them to join `extended_pan_id`.
    ///
    /// herdsman-converters doesn't wait for the channel to be restored; this does, so a
    /// Touchlink operation started right after can't have its channel moved back under it.
    pub async fn touchlink_hue_reset(
        &self,
        extended_pan_id: u64,
        serial_numbers: &[u32],
    ) -> CoreResult<()> {
        let zcl = hue_reset_request(extended_pan_id, serial_numbers)?;
        let link = self.start_touchlink()?;
        let sent = hue_reset_on_every_channel(link, &zcl).await;
        self.end_touchlink(link, sent).await
    }

    /// herdsman `Touchlink.stop` (in `Controller.stop`): restores the channel of an operation
    /// that didn't end.
    pub(super) async fn stop_touchlink(&self) {
        if !self.lock().session.touchlink_running() {
            return;
        }
        let restored = match self.link() {
            Ok(link) => restore_channel(link).await,
            Err(e) => Err(e),
        };
        self.lock().session.end_touchlink();
        if let Err(e) = restored {
            tracing::error!("Failed to stop Touchlink: Error: {e:#}");
        }
    }

    fn start_touchlink(&self) -> CoreResult<&Link> {
        let link = self.link()?;
        if !self.lock().session.start_touchlink() {
            return Err(CoreError::TouchlinkBusy);
        }
        Ok(link)
    }

    /// herdsman's `finally`: restores the channel and ends the operation. A failed restore is
    /// the operation's error.
    async fn end_touchlink<T>(&self, link: &Link, result: Result<T>) -> CoreResult<T> {
        let restored = restore_channel(link).await;
        self.lock().session.end_touchlink();
        restored?;
        Ok(result?)
    }

    async fn scan_channels(&self, link: &Link) -> Result<Vec<TouchlinkDevice>> {
        let mut found = vec![];
        for channel in SCAN_CHANNELS {
            set_channel(link, channel).await?;
            // TODO in herdsman: multiple responses are not handled yet.
            match self.scan_request(rand::random()).await {
                Ok(ieee) => {
                    tracing::debug!("Got scan response on channel '{channel}' of '{ieee}'");
                    found.push(TouchlinkDevice { ieee, channel });
                }
                Err(e) => scan_failed(&e),
            }
        }
        Ok(found)
    }

    /// Scans `channel` and identifies `ieee`; the transaction of both.
    async fn identify(&self, link: &Link, ieee: Ieee, channel: u8) -> Result<u32> {
        let transaction = rand::random();
        set_channel(link, channel).await?;
        self.scan_request(transaction).await?;
        tracing::debug!("Got scan response on channel '{channel}'");
        tracing::debug!("Identifying '{ieee}'");
        send(link, ieee, &identify_request(transaction)).await?;
        Ok(transaction)
    }

    async fn factory_reset(&self, link: &Link, ieee: Ieee, channel: u8) -> Result<()> {
        let transaction = self.identify(link, ieee, channel).await?;
        reset_identified(
            link,
            ieee,
            transaction,
            format!("Reset to factory new '{ieee}'"),
        )
        .await
    }

    async fn factory_reset_first(&self, link: &Link) -> Result<bool> {
        for channel in SCAN_CHANNELS {
            set_channel(link, channel).await?;
            match self.reset_answering(link, channel).await {
                Ok(()) => return Ok(true),
                Err(e) => scan_failed(&e),
            }
        }
        Ok(false)
    }

    /// Resets the device that answers a scan on the current channel.
    async fn reset_answering(&self, link: &Link, channel: u8) -> Result<()> {
        let transaction = rand::random();
        let ieee = self.scan_request(transaction).await?;
        tracing::debug!("Got scan response on channel '{channel}'");
        // the device answered: identify it (a bulb flashes)
        tracing::debug!("Identifying");
        send(link, ieee, &identify_request(transaction)).await?;
        reset_identified(link, ieee, transaction, "Reset to factory new".into()).await
    }

    /// Broadcasts a scan request; the device that answered.
    async fn scan_request(&self, transaction: u32) -> Result<Ieee> {
        let request = ScanRequest {
            transaction_id: transaction,
            zigbee_information: 4,
            touchlink_information: 18,
        };
        self.inter_pan_request(&request, SCAN_TIMEOUT).await
    }
}

/// `hueResetRequest`'s frame (herdsman `sendRaw` with `interPan`, [`inter_pan_zcl`]) with
/// Signify's manufacturer code: the extended PAN ID
/// (`IEEE_ADDR`), the serial count and the serial numbers (`LIST_UINT32`).
fn hue_reset_request(extended_pan_id: u64, serial_numbers: &[u32]) -> Result<Vec<u8>> {
    let mut payload = extended_pan_id.to_le_bytes().to_vec();
    // herdsman-converters' `serialCount` is the list's length, a `UINT8`
    let count = u8::try_from(serial_numbers.len());
    payload.push(count.map_err(|_| anyhow::anyhow!("At most 255 serial numbers"))?);
    for serial in serial_numbers {
        payload.extend_from_slice(&serial.to_le_bytes());
    }
    Ok(inter_pan_zcl(HUE_RESET_REQUEST, Some(SIGNIFY), payload))
}

async fn hue_reset_on_every_channel(link: &Link, zcl: &[u8]) -> Result<()> {
    for channel in SCAN_CHANNELS {
        set_channel(link, channel).await?;
        match link.inter_pan_broadcast(TOUCHLINK_CLUSTER, zcl).await {
            Ok(()) => tokio::time::sleep(HUE_RESET_PAUSE).await,
            Err(e) => tracing::warn!("Hue reset request failed to send: 'Error: {e:#}'"),
        }
    }
    Ok(())
}

/// After the identify request of `transaction`: the pause, then the reset to factory new
/// (logged with herdsman's `log`, which differs between its two callers).
async fn reset_identified(link: &Link, ieee: Ieee, transaction: u32, log: String) -> Result<()> {
    tokio::time::sleep(IDENTIFY_BEFORE_RESET).await;
    tracing::debug!("{log}");
    let reset = ResetToFactoryNew {
        transaction_id: transaction,
    };
    send(link, ieee, &reset).await
}

fn identify_request(transaction: u32) -> IdentifyRequest {
    IdentifyRequest {
        transaction_id: transaction,
        duration: 65535,
    }
}

async fn send<C: ClusterCommand>(link: &Link, to: Ieee, command: &C) -> Result<()> {
    (link.inter_pan_unicast(to, C::CLUSTER_ID, &inter_pan_frame(command))).await
}

async fn set_channel(link: &Link, channel: u8) -> Result<()> {
    tracing::info!("Set InterPAN channel to '{channel}'");
    link.set_channel_inter_pan(channel).await
}

async fn restore_channel(link: &Link) -> Result<()> {
    tracing::info!("Restore InterPAN channel");
    link.restore_channel_inter_pan().await
}

/// herdsman logs a channel without an answer (`${error}`: `Error: <message>`).
fn scan_failed(e: &anyhow::Error) {
    tracing::warn!("Scan request failed or was not answered: 'Error: {e:#}'");
}

#[cfg(test)]
mod tests;
