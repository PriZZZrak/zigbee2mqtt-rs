//! The OTA Upgrade client: it downloads an image block by block and installs it.

use zigbee_primitives::wire::{Reader, Truncated, Writer};

use super::{DeviceState, SimDevice};

/// A simulated device's firmware.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SimFirmware {
    /// OTA image type.
    pub image_type: u16,
    /// Running file version.
    pub file_version: u32,
    /// The last image installed over the air, byte for byte.
    pub image: Vec<u8>,
    /// The device discards the next image it downloaded completely, and reports this status
    /// (0x96: invalid image) in its Upgrade End Request.
    pub reject_next: Option<u8>,
}

/// What identifies an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Image {
    manufacturer: u16,
    image_type: u16,
    file_version: u32,
}

/// A download in progress.
#[derive(Debug, Clone)]
pub(super) struct OtaDownload {
    image: Image,
    size: usize,
    data: Vec<u8>,
}

/// Bytes the device asks for at once.
const BLOCK: u8 = 48;

/// Commands of the OTA Upgrade cluster.
mod id {
    pub const IMAGE_NOTIFY: u8 = 0x00;
    pub const QUERY_NEXT_IMAGE_REQUEST: u8 = 0x01;
    pub const QUERY_NEXT_IMAGE_RESPONSE: u8 = 0x02;
    pub const IMAGE_BLOCK_REQUEST: u8 = 0x03;
    pub const IMAGE_BLOCK_RESPONSE: u8 = 0x05;
    pub const UPGRADE_END_REQUEST: u8 = 0x06;
    pub const UPGRADE_END_RESPONSE: u8 = 0x07;
}

impl Image {
    fn read(r: &mut Reader<'_>) -> Result<Image, Truncated> {
        Ok(Image {
            manufacturer: r.u16()?,
            image_type: r.u16()?,
            file_version: r.u32()?,
        })
    }

    /// The start every request of the client shares: a byte of field control or status, and the
    /// image.
    fn request(&self) -> Vec<u8> {
        let mut p = vec![0];
        p.put_u16(self.manufacturer);
        p.put_u16(self.image_type);
        p.put_u32(self.file_version);
        p
    }
}

impl OtaDownload {
    fn is_complete(&self) -> bool {
        self.data.len() >= self.size
    }

    /// Ask for the next block, or report the end.
    fn next_request(&self) -> (u8, Vec<u8>) {
        let mut p = self.image.request();
        if self.is_complete() {
            return (id::UPGRADE_END_REQUEST, p);
        }
        p.put_u32(u32::try_from(self.data.len()).unwrap_or(u32::MAX));
        p.put_u8(BLOCK);
        (id::IMAGE_BLOCK_REQUEST, p)
    }
}

impl SimDevice {
    /// Answer the OTA server's command with the next request, as (command, payload).
    pub(super) fn handle_ota(
        &mut self,
        state: &mut DeviceState,
        command: u8,
        payload: &[u8],
    ) -> Option<(u8, Vec<u8>)> {
        let mut r = Reader::new(payload);
        let firmware = self.firmware.as_mut()?;
        match command {
            id::IMAGE_NOTIFY => {
                let running = Image {
                    manufacturer: self.manufacturer_code,
                    image_type: firmware.image_type,
                    file_version: firmware.file_version,
                };
                Some((id::QUERY_NEXT_IMAGE_REQUEST, running.request()))
            }
            id::QUERY_NEXT_IMAGE_RESPONSE => {
                if r.u8().ok()? != 0 {
                    return None;
                }
                let download = OtaDownload {
                    image: Image::read(&mut r).ok()?,
                    size: usize::try_from(r.u32().ok()?).ok()?,
                    data: Vec::new(),
                };
                Some(state.ota.insert(download).next_request())
            }
            id::IMAGE_BLOCK_RESPONSE => {
                if r.u8().ok()? != 0 {
                    state.ota = None;
                    return None;
                }
                let download = state.ota.as_mut()?;
                Image::read(&mut r).ok()?;
                let offset = usize::try_from(r.u32().ok()?).ok()?;
                let data = r.u8_prefixed().ok()?;
                // a block it has already, or one further on, is asked for again
                if offset == download.data.len() {
                    download.data.extend_from_slice(data);
                }
                let (command, mut request) = download.next_request();
                if download.is_complete()
                    && let Some(status) = firmware.reject_next.take()
                {
                    request[0] = status;
                    state.ota = None;
                }
                Some((command, request))
            }
            id::UPGRADE_END_RESPONSE => {
                let download = state.ota.take()?;
                firmware.file_version = download.image.file_version;
                firmware.image = download.data;
                None
            }
            _ => None,
        }
    }
}
