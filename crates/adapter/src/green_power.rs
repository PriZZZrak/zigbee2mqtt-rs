//! Green Power frames a coordinator's stack received and parsed itself (EmberZNet's Green Power
//! endpoint, deCONZ's `ZGP_DATA_INDICATION`): the rest of the program expects the greenPower
//! ZCL frame a proxy would send, so each adapter puts one back together with [`Notification`].

use crate::AdapterEvent;
use protocol::green_power::{CLUSTER, ENDPOINT, GROUP, PROFILE};

/// The fields of a greenPower `notification` / `commissioningNotification` (client to
/// server, herdsman's `gpdHeader` with the device's source ID).
pub(crate) struct Notification<'a> {
    pub sequence_number: u8,
    /// [`protocol::green_power::NOTIFICATION`] or `COMMISSIONING_NOTIFICATION`
    pub command: u8,
    pub options: u16,
    pub source_id: u32,
    pub frame_counter: u32,
    pub gpd_command: u8,
    pub payload: &'a [u8],
    pub lqi: u8,
    /// herdsman `wasBroadcast`
    pub broadcast: bool,
}

impl Notification<'_> {
    /// The frame as received from the device's source ID (its low 16 bits as the sender: the
    /// core falls back to the coordinator when no proxy is named); `None` for a payload longer
    /// than its one byte length allows.
    pub(crate) fn event(self) -> Option<AdapterEvent> {
        let payload_size = u8::try_from(self.payload.len()).ok()?;
        // frame control: cluster specific, client to server, default response not disabled
        let mut data = vec![0x01, self.sequence_number, self.command];
        data.extend_from_slice(&self.options.to_le_bytes());
        data.extend_from_slice(&self.source_id.to_le_bytes());
        data.extend_from_slice(&self.frame_counter.to_le_bytes());
        data.push(self.gpd_command);
        data.push(payload_size);
        data.extend_from_slice(self.payload);
        let [low, high, ..] = self.source_id.to_le_bytes();
        Some(AdapterEvent::Message {
            sender: u16::from_le_bytes([low, high]),
            profile: PROFILE,
            cluster: CLUSTER,
            src_endpoint: ENDPOINT,
            lqi: self.lqi,
            group: GROUP,
            broadcast: self.broadcast,
            data,
        })
    }
}
