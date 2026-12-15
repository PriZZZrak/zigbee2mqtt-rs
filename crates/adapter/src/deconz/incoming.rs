//! What the firmware received, as [`AdapterEvent`]s (zigbee-herdsman deconz adapter
//! `checkReceivedDataPayload`, `checkReceivedGreenPowerIndication`; frame parser
//! `parseGreenPowerDataIndication`).

use zigbee_deconz::{Address, ApsIndication};

use crate::AdapterEvent;
use crate::green_power::Notification;
use protocol::green_power::NOTIFICATION;
use protocol::types::Ieee;
use protocol::zdo;

/// herdsman `NwkBroadcastAddress.BroadcastLowPowerRouters`: from here up an address is a
/// broadcast
const BROADCAST_LOW_POWER_ROUTERS: u16 = 0xfffb;

/// The events of a received APS frame. A ZDO device announce while joining is open is also a
/// joined device (herdsman: the deCONZ firmware reports joins no other way).
pub(super) fn indication(ind: ApsIndication, join_permitted: bool) -> Vec<AdapterEvent> {
    let Some(sender) = ind.source.nwk() else {
        tracing::debug!("Response APS-DATA.indication error: unsupported source address mode");
        return vec![];
    };
    let lqi = ind.lqi.unwrap_or(0);
    let mut events = vec![];
    if ind.profile == zdo::PROFILE {
        if ind.cluster == zdo::cluster::DEVICE_ANNOUNCE
            && join_permitted
            && let Some((nwk, ieee)) = announced(&ind.asdu)
        {
            events.push(AdapterEvent::DeviceJoined { nwk, ieee });
        }
        events.push(AdapterEvent::Message {
            sender,
            profile: zdo::PROFILE,
            cluster: ind.cluster,
            src_endpoint: ind.source_endpoint,
            lqi,
            group: 0,
            broadcast: false,
            data: ind.asdu,
        });
        return events;
    }
    let (group, broadcast) = match ind.destination {
        Address::Group(group) => (group, true),
        Address::Nwk(nwk) => (0, nwk >= BROADCAST_LOW_POWER_ROUTERS),
        _ => (0, false),
    };
    events.push(AdapterEvent::Message {
        sender,
        profile: ind.profile,
        cluster: ind.cluster,
        src_endpoint: ind.source_endpoint,
        lqi,
        group,
        broadcast,
        data: ind.asdu,
    });
    events
}

/// The addresses of a device announce (sequence number, NWK address, IEEE address,
/// capabilities).
fn announced(asdu: &[u8]) -> Option<(u16, Ieee)> {
    let nwk = u16::from_le_bytes(asdu.get(1..3)?.try_into().ok()?);
    let ieee = u64::from_le_bytes(asdu.get(3..11)?.try_into().ok()?);
    Some((nwk, Ieee(ieee)))
}

/// herdsman `GpApplicationId`
const APP_SRC_ID: u8 = 0;
const APP_IEEE: u8 = 2;
/// herdsman `ZgpConstants`
const GP_NWK_PROTOCOL_VERSION: u8 = 3;
const GP_NWK_DATA_FRAME: u8 = 0;
const GP_NWK_MAINTENANCE_FRAME: u8 = 1;
const GP_NWK_FRAME_CONTROL_EXTENSION: u8 = 0x80;

/// A Green Power frame (herdsman `parseGreenPowerDataIndication`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct GpdFrame<'a> {
    options: u16,
    source_id: u32,
    frame_counter: u32,
    command_id: u8,
    payload: &'a [u8],
}

fn parse_gpd(payload: &[u8]) -> Option<GpdFrame<'_>> {
    fn u32_le(r: &mut impl Iterator<Item = u8>) -> Option<u32> {
        Some(u32::from_le_bytes([
            r.next()?,
            r.next()?,
            r.next()?,
            r.next()?,
        ]))
    }
    let mut r = payload.iter().copied();
    let control = r.next()?;
    let frame_type = control & 0x03;
    if frame_type != GP_NWK_DATA_FRAME && frame_type != GP_NWK_MAINTENANCE_FRAME {
        return None;
    }
    if (control >> 2) & 0x03 != GP_NWK_PROTOCOL_VERSION {
        return None;
    }
    let extended = control & GP_NWK_FRAME_CONTROL_EXTENSION != 0;
    let ext_control = if extended { r.next()? } else { 0 };
    let options = u16::from(ext_control) | u16::from(control) << 8;
    let app_id = ext_control & 7;
    let security_level = (ext_control >> 3) & 3;
    // the application ID 1 (LPED) is dropped, as the specification says
    if app_id != APP_SRC_ID && app_id != APP_IEEE {
        return None;
    }
    let mut source_id = 0;
    if app_id == APP_SRC_ID && frame_type == GP_NWK_DATA_FRAME {
        source_id = u32_le(&mut r)?;
    }
    let mut frame_counter = 0;
    let mut mic_size = 0;
    if extended && frame_type == GP_NWK_DATA_FRAME {
        if app_id == APP_IEEE {
            r.next()?; // endpoint
        }
        match security_level {
            1 => mic_size = 2,
            2 | 3 => {
                frame_counter = u32_le(&mut r)?;
                mic_size = 4;
            }
            _ => {}
        }
    }
    let command_id = r.next()?;
    let start = payload.len() - r.len();
    let Some(end) = payload.len().checked_sub(mic_size).filter(|e| *e >= start) else {
        tracing::error!("GPD payload length < 0");
        return None;
    };
    Some(GpdFrame {
        options,
        source_id,
        frame_counter,
        command_id,
        payload: payload.get(start..end)?,
    })
}

/// herdsman's `lastReceivedGpInd`: the same frame received again is dropped.
#[derive(Debug, Default)]
pub(super) struct GreenPower {
    last: Option<(u32, u8, u32)>,
}

impl GreenPower {
    /// herdsman `checkReceivedGreenPowerIndication`: always a `notification` (herdsman's
    /// deCONZ adapter sends a commissioning frame as one too), as a broadcast, link quality
    /// 0xff.
    pub(super) fn indication(&mut self, seq: u8, payload: &[u8]) -> Option<AdapterEvent> {
        let f = parse_gpd(payload)?;
        let key = (f.source_id, f.command_id, f.frame_counter);
        if self.last == Some(key) {
            return None;
        }
        self.last = Some(key);
        Notification {
            sequence_number: seq,
            command: NOTIFICATION,
            options: f.options,
            source_id: f.source_id,
            frame_counter: f.frame_counter,
            gpd_command: f.command_id,
            payload: f.payload,
            lqi: 0xff,
            broadcast: true,
        }
        .event()
    }
}

#[cfg(test)]
mod tests;
