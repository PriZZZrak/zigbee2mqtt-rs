//! Tuya's cluster 0xEF00: the state of the device is a set of numbered datapoints.

use std::collections::BTreeMap;

use zigbee_primitives::wire::{Reader, Truncated, Writer};
use zigbee_zcl::{Direction, status};

use super::{Context, DeviceState, Reaction, SimDevice};

/// The cluster.
pub(super) const CLUSTER: u16 = 0xEF00;

/// Its commands.
mod id {
    pub const DATA_REQUEST: u8 = 0x00;
    pub const DATA_RESPONSE: u8 = 0x01;
    pub const DATA_REPORT: u8 = 0x02;
    pub const DATA_QUERY: u8 = 0x03;
    pub const MCU_VERSION_REQUEST: u8 = 0x10;
    pub const MCU_VERSION_RESPONSE: u8 = 0x11;
    /// The answer to the device's own time request.
    pub const MCU_SYNC_TIME: u8 = 0x24;
}

/// The MCU firmware version the device reports (1.0.0).
const MCU_VERSION: u8 = 0x40;

/// The value of a Tuya datapoint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TuyaValue {
    /// Bytes.
    Raw(Vec<u8>),
    /// A switch.
    Bool(bool),
    /// A number.
    Number(i32),
    /// Text.
    Text(String),
    /// One of a list.
    Enum(u8),
    /// Flags.
    Bitmap(Vec<u8>),
}

impl TuyaValue {
    fn write(&self, dp: u8, w: &mut Vec<u8>) {
        let (kind, data) = match self {
            TuyaValue::Raw(b) => (0, b.clone()),
            TuyaValue::Bool(v) => (1, vec![u8::from(*v)]),
            TuyaValue::Number(v) => (2, v.to_be_bytes().to_vec()),
            TuyaValue::Text(s) => (3, s.as_bytes().to_vec()),
            TuyaValue::Enum(v) => (4, vec![*v]),
            TuyaValue::Bitmap(b) => (5, b.clone()),
        };
        w.extend_from_slice(&[dp, kind]);
        let length = u16::try_from(data.len()).unwrap_or(u16::MAX);
        w.extend_from_slice(&length.to_be_bytes());
        w.extend_from_slice(&data);
    }

    fn read(r: &mut Reader<'_>) -> Result<(u8, TuyaValue), Truncated> {
        let (dp, kind) = (r.u8()?, r.u8()?);
        let length = u16::from_be_bytes(r.array()?);
        let data = r.bytes(usize::from(length))?;
        let first = data.first().copied().unwrap_or(0);
        let value = match kind {
            1 => TuyaValue::Bool(first != 0),
            2 => TuyaValue::Number(i32::from_be_bytes(data.try_into().unwrap_or_default())),
            3 => TuyaValue::Text(String::from_utf8_lossy(data).into_owned()),
            4 => TuyaValue::Enum(first),
            5 => TuyaValue::Bitmap(data.to_vec()),
            _ => TuyaValue::Raw(data.to_vec()),
        };
        Ok((dp, value))
    }
}

fn read_all(r: &mut Reader<'_>) -> Result<BTreeMap<u8, TuyaValue>, Truncated> {
    let mut all = BTreeMap::new();
    while !r.is_empty() {
        let (dp, value) = TuyaValue::read(r)?;
        all.insert(dp, value);
    }
    Ok(all)
}

impl SimDevice {
    /// A command of the host: the status, and the commands the device answers with.
    pub(super) fn handle_tuya(
        &mut self,
        state: &mut DeviceState,
        command: u8,
        payload: &[u8],
    ) -> (u8, Vec<(u8, Vec<u8>)>) {
        let mut r = Reader::new(payload);
        let reply = match command {
            id::DATA_REQUEST => {
                let Ok(written) = r.u16().and_then(|_| read_all(&mut r)) else {
                    return (status::MALFORMED_COMMAND, Vec::new());
                };
                self.datapoints.extend(written.clone());
                vec![data(state, id::DATA_RESPONSE, &written)]
            }
            id::DATA_QUERY => vec![data(state, id::DATA_REPORT, &self.datapoints)],
            id::MCU_VERSION_REQUEST => {
                let mut version = payload.get(..2).unwrap_or(&[0, 0]).to_vec();
                version.put_u8(MCU_VERSION);
                vec![(id::MCU_VERSION_RESPONSE, version)]
            }
            id::MCU_SYNC_TIME => Vec::new(),
            _ => return (status::UNSUP_COMMAND, Vec::new()),
        };
        (status::SUCCESS, reply)
    }

    /// A datapoint changes on the device: it reports it to the coordinator, bound or not.
    pub(crate) fn set_datapoint(
        &mut self,
        state: &mut DeviceState,
        _: &Context,
        dp: u8,
        value: TuyaValue,
    ) -> Reaction {
        self.datapoints.insert(dp, value.clone());
        let (command, payload) = data(state, id::DATA_REPORT, &BTreeMap::from([(dp, value)]));
        let endpoint = self.endpoint_with(CLUSTER).unwrap_or(1);
        self.to_coordinator(
            state,
            (endpoint, CLUSTER),
            (Direction::ServerToClient, command, payload),
        )
    }
}

/// A command carrying datapoints.
fn data(
    state: &mut DeviceState,
    command: u8,
    datapoints: &BTreeMap<u8, TuyaValue>,
) -> (u8, Vec<u8>) {
    state.tuya_seq = state.tuya_seq.wrapping_add(1);
    let mut payload = state.tuya_seq.to_be_bytes().to_vec();
    for (dp, value) in datapoints {
        value.write(*dp, &mut payload);
    }
    (command, payload)
}
