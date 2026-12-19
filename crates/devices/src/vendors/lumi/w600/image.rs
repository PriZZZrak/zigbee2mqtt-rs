//! The weekly schedule as the OTA image the W600 downloads: an OTA header and one element with
//! the entries (`SCH2`).

use anyhow::{Result, bail};

use super::super::MANUFACTURER_CODE;

pub(super) const IMAGE_TYPE: u16 = 0x1400;
pub(super) const FILE_VERSION: u32 = 0x0000_0100;

const HEADER_STRING: &[u8; 20] = b"ROUTERX-ENCRYPTEDO00";
const HEADER_LENGTH: u16 = 56;

/// An entry of the schedule.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Record {
    /// Bit 0 is Sunday
    pub(super) day_mask: u8,
    pub(super) minutes: u16,
    pub(super) preset: u8,
}

/// `encodeW600WeeklyScheduleSch2`
fn entries(records: &[Record]) -> Result<Vec<u8>> {
    let Ok(count) = u8::try_from(records.len()) else {
        bail!("Weekly schedule contains too many entries");
    };
    let mut data = b"SCH2".to_vec();
    data.push(count);
    for record in records {
        let [low, high] = record.minutes.to_le_bytes();
        data.extend([record.day_mask, low, high, 0x01, record.preset]);
        data.extend([0; 7]);
    }
    Ok(data)
}

/// `computeW600WeeklyScheduleCrc32`: CRC-32 (IEEE)
fn crc32(data: &[u8]) -> u32 {
    !data.iter().fold(!0_u32, |crc, byte| {
        (0..8).fold(crc ^ u32::from(*byte), |crc, _| {
            (crc >> 1) ^ if crc & 1 == 1 { 0xedb8_8320 } else { 0 }
        })
    })
}

fn length(data: &[u8]) -> [u8; 4] {
    let length = u32::try_from(data.len()).expect("at most 255 entries of 12 bytes");
    length.to_le_bytes()
}

/// `buildW600WeeklyScheduleSubelement`
fn element(entries: &[u8]) -> Vec<u8> {
    let mut data = vec![0; 35];
    data[0..4].copy_from_slice(&0x014f_u32.to_le_bytes());
    data[22..25].copy_from_slice(&[0x01, 0x04, 0x01]);
    data[34] = 0x04;
    data.extend(entries);
    // the bytes after the first 14
    let rest = length(&data[14..]);
    data[4..8].copy_from_slice(&rest);
    let crc = crc32(&data);
    data[10..14].copy_from_slice(&crc.to_le_bytes());
    data
}

/// `buildW600WeeklyScheduleImage`
pub(super) fn build(records: &[Record]) -> Result<Vec<u8>> {
    let element = element(&entries(records)?);
    let mut image = 0x0bee_f11e_u32.to_le_bytes().to_vec();
    for field in [0x0100, HEADER_LENGTH, 0, MANUFACTURER_CODE, IMAGE_TYPE] {
        image.extend(field.to_le_bytes());
    }
    image.extend(FILE_VERSION.to_le_bytes());
    // the Zigbee stack version
    image.extend(2_u16.to_le_bytes());
    image.extend(HEADER_STRING);
    image.resize(HEADER_LENGTH.into(), 0);
    image.extend(0xf006_u16.to_le_bytes());
    image.extend(length(&element));
    image.extend(element);
    let total = length(&image);
    image[52..56].copy_from_slice(&total);
    Ok(image)
}
