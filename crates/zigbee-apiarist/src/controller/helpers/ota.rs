//! OTA image/index primitives.
//!
//! Ported from `.upstream/zigbee-herdsman/src/controller/helpers/ota.ts`
//! (zigbee-herdsman 11.2.0, c1a54e3d). This module is deliberately
//! transport-free: it validates, parses and matches firmware. HTTP fetching
//! and the device OTA session live above it.
//!
//! Difference from upstream: upstream keeps the complete firmware in a Node
//! `Buffer`. Routerich has little RAM, so a parsed image keeps only the header
//! and element metadata; block payloads are read on demand from the backing
//! memory or file.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::Value;
use sha2::{Digest, Sha512};

/// `UPGRADE_FILE_IDENTIFIER` (`ota.ts:66-67`), little-endian bytes.
pub const UPGRADE_FILE_IDENTIFIER: u32 = 0x0beef11e;
pub const UPGRADE_FILE_IDENTIFIER_BUF: [u8; 4] = [0x1e, 0xf1, 0xee, 0x0b];

/// Upstream `ZIGBEE_OTA_LATEST_URL` / `ZIGBEE_OTA_PREVIOUS_URL` (`ota.ts:55-56`).
pub const ZIGBEE_OTA_LATEST_URL: &str =
    "https://raw.githubusercontent.com/Koenkk/zigbee-OTA/master/index.json";
pub const ZIGBEE_OTA_PREVIOUS_URL: &str =
    "https://raw.githubusercontent.com/Koenkk/zigbee-OTA/master/index1.json";

/// Manufacturer quirks used by `buildImageBlockPayload` (`ota.ts:352-366`).
pub const MANUFACTURER_INSTA_GMBH: u16 = 0x117a;
pub const MANUFACTURER_DRESDEN_ELEKTRONIK: u16 = 0x1135;
pub const MANUFACTURER_LEGRAND_GROUP: u16 = 0x1021;
pub const MANUFACTURER_ROBERT_BOSCH_GMBH: u16 = 0x1209;
pub const MANUFACTURER_SHENZHEN_COOLKIT: u16 = 0x1286;

/// `GEN_OTA_CLUSTER_ID`.
pub const GEN_OTA_CLUSTER_ID: u16 = 0x0019;
pub const QUERY_NEXT_IMAGE_REQUEST_ID: u8 = 1;
pub const QUERY_NEXT_IMAGE_RESPONSE_ID: u8 = 2;
pub const IMAGE_BLOCK_REQUEST_ID: u8 = 3;
pub const IMAGE_PAGE_REQUEST_ID: u8 = 4;
pub const IMAGE_BLOCK_RESPONSE_ID: u8 = 5;
pub const UPGRADE_END_REQUEST_ID: u8 = 6;
pub const UPGRADE_END_RESPONSE_ID: u8 = 7;
pub const IMAGE_NOTIFY_ID: u8 = 0;

pub const STATUS_SUCCESS: u8 = 0x00;
pub const STATUS_NO_IMAGE_AVAILABLE: u8 = 0x98;
pub const STATUS_ABORT: u8 = 0x95;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OtaTagId {
    UpgradeImage = 0x0000,
    EcdsaSignatureCryptoSuite1 = 0x0001,
    EcdsaSigningCertificateCryptoSuite1 = 0x0002,
    ImageIntegrityCode = 0x0003,
    PictureData = 0x0004,
    EcdsaSignatureCryptoSuite2 = 0x0005,
    EcdsaSigningCertificateCryptoSuite2 = 0x0006,
    TelinkAes = 0xf000,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtaImageHeader {
    pub ota_upgrade_file_identifier: u32,
    pub ota_header_version: u16,
    pub ota_header_length: u16,
    pub ota_header_field_control: u16,
    pub manufacturer_code: u16,
    pub image_type: u16,
    pub file_version: u32,
    pub zigbee_stack_version: u16,
    pub ota_header_string: String,
    pub total_image_size: u32,
    pub security_credential_version: Option<u8>,
    pub upgrade_file_destination: Option<Vec<u8>>,
    pub minimum_hardware_version: Option<u16>,
    pub maximum_hardware_version: Option<u16>,
}

/// Element metadata. The bytes stay in the backing firmware and are read when
/// a block response is built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtaImageElement {
    pub tag_id: u16,
    pub length: u32,
    /// Offset of the element payload from the start of the OTA image.
    pub data_offset: u32,
}

#[derive(Clone, Debug)]
pub enum OtaFirmwareBacking {
    Memory(Arc<Vec<u8>>),
    File {
        path: PathBuf,
        /// Kept open for the duration of the image so block responses do not
        /// reopen the firmware file thousands of times.
        handle: Arc<Mutex<Option<File>>>,
    },
}

/// Firmware bytes plus the offset of the OTA magic. Some vendor files carry a
/// manufacturer-specific prefix before `UPGRADE_FILE_IDENTIFIER`.
#[derive(Clone, Debug)]
pub struct OtaFirmware {
    backing: OtaFirmwareBacking,
    base_offset: u64,
    len: u64,
}

impl PartialEq for OtaFirmware {
    fn eq(&self, other: &Self) -> bool {
        if self.base_offset != other.base_offset || self.len != other.len {
            return false;
        }
        match (&self.backing, &other.backing) {
            (OtaFirmwareBacking::Memory(left), OtaFirmwareBacking::Memory(right)) => left == right,
            (
                OtaFirmwareBacking::File { path: left, .. },
                OtaFirmwareBacking::File { path: right, .. },
            ) => left == right,
            _ => false,
        }
    }
}

impl Eq for OtaFirmware {}

impl OtaFirmware {
    /// Locate the OTA magic, optionally verify SHA-512, and keep the bytes.
    pub fn from_bytes(bytes: Vec<u8>, sha512_hex: Option<&str>) -> Result<Self, String> {
        let start = locate_magic(&bytes)?;
        if let Some(expected) = sha512_hex.filter(|value| !value.is_empty()) {
            let actual = hex_digest(&bytes);
            if !actual.eq_ignore_ascii_case(expected.trim()) {
                return Err("File checksum validation failed".to_owned());
            }
        }
        let len = bytes.len() as u64 - start as u64;
        Ok(Self {
            backing: OtaFirmwareBacking::Memory(Arc::new(bytes)),
            base_offset: start as u64,
            len,
        })
    }

    /// Streaming variant of [`Self::from_bytes`] for files under the data
    /// directory. The file is hashed and scanned in bounded chunks and is not
    /// loaded into memory.
    pub fn from_file(path: impl AsRef<Path>, sha512_hex: Option<&str>) -> Result<Self, String> {
        let path = path.as_ref().to_path_buf();
        let mut file = File::open(&path)
            .map_err(|error| format!("Failed to open OTA file '{}': {error}", path.display()))?;
        let file_len = file
            .metadata()
            .map_err(|error| format!("Failed to stat OTA file '{}': {error}", path.display()))?
            .len();
        if file_len < UPGRADE_FILE_IDENTIFIER_BUF.len() as u64 {
            return Err("Not a valid OTA file".to_owned());
        }

        let mut hasher = Sha512::new();
        let mut magic_offset = None;
        let mut carry: Vec<u8> = Vec::new();
        let mut absolute = 0u64;
        let mut buffer = vec![0u8; 64 * 1024];
        loop {
            let read = file.read(&mut buffer).map_err(|error| {
                format!("Failed to read OTA file '{}': {error}", path.display())
            })?;
            if read == 0 {
                break;
            }
            let chunk = &buffer[..read];
            hasher.update(chunk);
            if magic_offset.is_none() {
                let mut scan = carry.clone();
                scan.extend_from_slice(chunk);
                if let Some(index) = scan
                    .windows(UPGRADE_FILE_IDENTIFIER_BUF.len())
                    .position(|window| window == UPGRADE_FILE_IDENTIFIER_BUF)
                {
                    magic_offset = Some(absolute - carry.len() as u64 + index as u64);
                } else {
                    let keep = UPGRADE_FILE_IDENTIFIER_BUF.len().saturating_sub(1);
                    carry = scan[scan.len().saturating_sub(keep)..].to_vec();
                }
            }
            absolute += read as u64;
        }

        let magic_offset = magic_offset.ok_or_else(|| "Not a valid OTA file".to_owned())?;
        if let Some(expected) = sha512_hex.filter(|value| !value.is_empty()) {
            let actual = hex_digest_bytes(hasher.finalize());
            if !actual.eq_ignore_ascii_case(expected.trim()) {
                return Err("File checksum validation failed".to_owned());
            }
        }
        let len = file_len - magic_offset;
        if len < 56 {
            return Err("Not a valid OTA file".to_owned());
        }
        Ok(Self {
            backing: OtaFirmwareBacking::File {
                path,
                handle: Arc::new(Mutex::new(None)),
            },
            base_offset: magic_offset,
            len,
        })
    }

    pub fn len(&self) -> u64 {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn path(&self) -> Option<&Path> {
        match &self.backing {
            OtaFirmwareBacking::File { path, .. } => Some(path),
            OtaFirmwareBacking::Memory(_) => None,
        }
    }

    fn read_range(&self, offset: u64, length: u64) -> Result<Vec<u8>, String> {
        let end = offset
            .checked_add(length)
            .ok_or_else(|| "OTA read range overflow".to_owned())?;
        if end > self.len {
            return Err("OTA image is truncated".to_owned());
        }
        match &self.backing {
            OtaFirmwareBacking::Memory(bytes) => {
                let start = (self.base_offset + offset) as usize;
                let end = start + length as usize;
                Ok(bytes[start..end].to_vec())
            }
            OtaFirmwareBacking::File { path, handle } => {
                let mut guard = handle.lock().unwrap();
                if guard.is_none() {
                    *guard = Some(File::open(path).map_err(|error| {
                        format!("Failed to open OTA file '{}': {error}", path.display())
                    })?);
                }
                let file = guard.as_mut().expect("file handle initialized");
                file.seek(SeekFrom::Start(self.base_offset + offset))
                    .map_err(|error| format!("Failed to seek OTA file: {error}"))?;
                let mut buffer = vec![0u8; length as usize];
                file.read_exact(&mut buffer)
                    .map_err(|error| format!("Failed to read OTA file: {error}"))?;
                Ok(buffer)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtaImage {
    pub header: OtaImageHeader,
    pub elements: Vec<OtaImageElement>,
    pub firmware: OtaFirmware,
}

impl OtaImage {
    pub fn total_image_size(&self) -> u32 {
        self.header.total_image_size
    }

    /// Read a byte range from the backing memory or open file handle.
    pub fn read_block(&self, offset: u32, length: u32) -> Result<Vec<u8>, String> {
        self.firmware.read_range(offset as u64, length as u64)
    }
}

fn locate_magic(bytes: &[u8]) -> Result<usize, String> {
    bytes
        .windows(UPGRADE_FILE_IDENTIFIER_BUF.len())
        .position(|window| window == UPGRADE_FILE_IDENTIFIER_BUF)
        .ok_or_else(|| "Not a valid OTA file".to_owned())
}

/// Upstream `validateFirmware` (`ota.ts:134-149`): find the OTA magic and
/// optionally verify SHA-512 over the whole file. Kept for callers that
/// already hold a slice; the bridge uses [`OtaFirmware::from_bytes`] /
/// [`OtaFirmware::from_file`].
pub fn validate_firmware(file: &[u8], sha512_hex: Option<&str>) -> Result<Vec<u8>, String> {
    let start = locate_magic(file)?;
    if let Some(expected) = sha512_hex.filter(|value| !value.is_empty()) {
        let actual = hex_digest(file);
        if !actual.eq_ignore_ascii_case(expected.trim()) {
            return Err("File checksum validation failed".to_owned());
        }
    }
    Ok(file[start..].to_vec())
}

fn read_u16(buffer: &[u8], offset: usize) -> Result<u16, String> {
    let bytes = buffer
        .get(offset..offset + 2)
        .ok_or_else(|| format!("OTA image is truncated at offset {offset}"))?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn read_u32(buffer: &[u8], offset: usize) -> Result<u32, String> {
    let bytes = buffer
        .get(offset..offset + 4)
        .ok_or_else(|| format!("OTA image is truncated at offset {offset}"))?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn read_u8(buffer: &[u8], offset: usize) -> Result<u8, String> {
    buffer
        .get(offset)
        .copied()
        .ok_or_else(|| format!("OTA image is truncated at offset {offset}"))
}

/// Upstream `parseOtaHeader` (`ota.ts:218-263`).
pub fn parse_ota_header(buffer: &[u8]) -> Result<OtaImageHeader, String> {
    let identifier = read_u32(buffer, 0)?;
    if identifier != UPGRADE_FILE_IDENTIFIER {
        return Err("Not a valid OTA file".to_owned());
    }
    let ota_header_version = read_u16(buffer, 4)?;
    let ota_header_length = read_u16(buffer, 6)?;
    let ota_header_field_control = read_u16(buffer, 8)?;
    let manufacturer_code = read_u16(buffer, 10)?;
    let image_type = read_u16(buffer, 12)?;
    let file_version = read_u32(buffer, 14)?;
    let zigbee_stack_version = read_u16(buffer, 18)?;
    let ota_header_string = String::from_utf8_lossy(&buffer[20..52])
        .trim_end_matches('\0')
        .to_string();
    let total_image_size = read_u32(buffer, 52)?;

    let mut position = 56usize;
    let mut security_credential_version = None;
    let mut upgrade_file_destination = None;
    let mut minimum_hardware_version = None;
    let mut maximum_hardware_version = None;
    if ota_header_field_control & 1 != 0 {
        security_credential_version = Some(read_u8(buffer, position)?);
        position += 1;
    }
    if ota_header_field_control & 2 != 0 {
        let end = position + 8;
        let destination = buffer
            .get(position..end)
            .ok_or_else(|| format!("OTA image is truncated at offset {position}"))?;
        upgrade_file_destination = Some(destination.to_vec());
        position = end;
    }
    if ota_header_field_control & 4 != 0 {
        minimum_hardware_version = Some(read_u16(buffer, position)?);
        position += 2;
        maximum_hardware_version = Some(read_u16(buffer, position)?);
        position += 2;
    }
    // Upstream starts element parsing at `otaHeaderLength` and tolerates
    // vendor padding. Only a header that is too short for its own fields is
    // invalid.
    if position > ota_header_length as usize {
        return Err(format!(
            "OTA header length mismatch: header says {ota_header_length}, parsed {position}"
        ));
    }

    Ok(OtaImageHeader {
        ota_upgrade_file_identifier: identifier,
        ota_header_version,
        ota_header_length,
        ota_header_field_control,
        manufacturer_code,
        image_type,
        file_version,
        zigbee_stack_version,
        ota_header_string,
        total_image_size,
        security_credential_version,
        upgrade_file_destination,
        minimum_hardware_version,
        maximum_hardware_version,
    })
}

/// Upstream `parseOtaSubElement` metadata split (`ota.ts:265-277`): Telink AES
/// carries two extra info bytes before the payload.
pub fn parse_ota_sub_element(
    buffer: &[u8],
    position: usize,
) -> Result<(OtaImageElement, usize), String> {
    let tag_id = read_u16(buffer, position)?;
    let length = read_u32(buffer, position + 2)?;
    let meta_offset = if tag_id == OtaTagId::TelinkAes as u16 {
        8
    } else {
        6
    };
    let data_offset = position
        .checked_add(meta_offset)
        .ok_or_else(|| "OTA image element offset overflow".to_owned())?;
    let end = data_offset
        .checked_add(length as usize)
        .ok_or_else(|| "OTA image element length overflow".to_owned())?;
    if end > buffer.len() {
        return Err(format!("OTA image element at {position} is truncated"));
    }
    Ok((
        OtaImageElement {
            tag_id,
            length,
            data_offset: data_offset as u32,
        },
        meta_offset,
    ))
}

/// Parse an in-memory firmware image. The bytes are retained for block
/// responses.
pub fn parse_ota_image(buffer: &[u8]) -> Result<OtaImage, String> {
    let firmware = OtaFirmware::from_bytes(buffer.to_vec(), None)?;
    parse_ota_firmware(firmware)
}

/// Parse firmware from any backing source. Only the header and element
/// metadata are read; block data is read lazily.
pub fn parse_ota_firmware(firmware: OtaFirmware) -> Result<OtaImage, String> {
    let header_bytes = firmware.read_range(0, 56)?;
    let header = parse_ota_header(&header_bytes)?;
    let header_length = header.ota_header_length as u64;
    if header_length < 56 || header_length > 4096 {
        return Err("Invalid OTA header length".to_owned());
    }
    let total = header.total_image_size as u64;
    if total > firmware.len() {
        return Err(format!(
            "OTA image size mismatch: header says {total}, file has {}",
            firmware.len()
        ));
    }
    let full_header = firmware.read_range(0, header_length)?;
    let header = parse_ota_header(&full_header)?;

    let mut elements = Vec::new();
    let mut position = header_length;
    while position < total {
        let prefix = firmware.read_range(position, 6)?;
        let tag_id = u16::from_le_bytes([prefix[0], prefix[1]]);
        let length = u32::from_le_bytes([prefix[2], prefix[3], prefix[4], prefix[5]]);
        let meta_offset = if tag_id == OtaTagId::TelinkAes as u16 {
            8
        } else {
            6
        };
        let data_offset = position + meta_offset;
        let end = data_offset
            .checked_add(length as u64)
            .ok_or_else(|| "OTA image element length overflow".to_owned())?;
        if end > total {
            return Err(format!("OTA image element at {position} is truncated"));
        }
        elements.push(OtaImageElement {
            tag_id,
            length,
            data_offset: data_offset as u32,
        });
        position = end;
    }
    if position != total {
        return Err("Size mismatch".to_owned());
    }
    Ok(OtaImage {
        header,
        elements,
        firmware,
    })
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OtaExtraMetas {
    pub model_id: Option<String>,
    pub manufacturer_name: Option<String>,
    pub hardware_version_min: Option<u16>,
    pub hardware_version_max: Option<u16>,
    pub ota_header_string: Option<String>,
}

impl OtaExtraMetas {
    /// Converter `definition.ota` JSON (`true` or an object).
    pub fn from_json(value: &Value) -> Self {
        let Some(object) = value.as_object() else {
            return Self::default();
        };
        let u16_value = |key: &str| {
            object
                .get(key)
                .and_then(Value::as_u64)
                .and_then(|value| u16::try_from(value).ok())
        };
        Self {
            model_id: object
                .get("modelId")
                .and_then(Value::as_str)
                .map(str::to_owned),
            manufacturer_name: object
                .get("manufacturerName")
                .and_then(Value::as_str)
                .map(str::to_owned),
            hardware_version_min: u16_value("hardwareVersionMin"),
            hardware_version_max: u16_value("hardwareVersionMax"),
            ota_header_string: object
                .get("otaHeaderString")
                .and_then(Value::as_str)
                .map(str::to_owned),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtaCurrentImage {
    pub manufacturer_code: u16,
    pub image_type: u16,
    pub file_version: u32,
    pub hardware_version: Option<u16>,
}

impl OtaCurrentImage {
    /// `queryNextImageRequest` / `upgradeEndRequest` payload.
    pub fn from_payload(payload: &Value) -> Result<Self, String> {
        let number = |key: &str| {
            payload
                .get(key)
                .and_then(Value::as_u64)
                .ok_or_else(|| format!("OTA payload lacks '{key}'"))
        };
        Ok(Self {
            manufacturer_code: u16::try_from(number("manufacturerCode")?)
                .map_err(|_| "manufacturerCode out of range".to_owned())?,
            image_type: u16::try_from(number("imageType")?)
                .map_err(|_| "imageType out of range".to_owned())?,
            file_version: u32::try_from(number("fileVersion")?)
                .map_err(|_| "fileVersion out of range".to_owned())?,
            hardware_version: payload
                .get("hardwareVersion")
                .and_then(Value::as_u64)
                .and_then(|value| u16::try_from(value).ok()),
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtaImageMeta {
    pub manufacturer_code: u16,
    pub image_type: u16,
    pub file_version: u32,
    pub url: String,
    pub sha512: Option<String>,
    pub model_id: Option<String>,
    pub manufacturer_name: Vec<String>,
    pub min_file_version: Option<u32>,
    pub max_file_version: Option<u32>,
    pub hardware_version_min: Option<u16>,
    pub hardware_version_max: Option<u16>,
    pub ota_header_string: Option<String>,
    pub force: bool,
    pub release_notes: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct OtaSource {
    pub url: Option<String>,
    pub downgrade: bool,
}

impl OtaSource {
    pub fn from_json(value: &Value) -> Self {
        Self {
            url: value.get("url").and_then(Value::as_str).map(str::to_owned),
            downgrade: value
                .get("downgrade")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OtaDataSettings {
    pub request_timeout: u64,
    pub response_delay: u64,
    pub base_size: u64,
}

impl Default for OtaDataSettings {
    fn default() -> Self {
        Self {
            request_timeout: 150_000,
            response_delay: 250,
            base_size: 50,
        }
    }
}

impl OtaDataSettings {
    /// `ota.*` settings with the upstream fallbacks (`otaUpdate.ts:130-140`).
    pub fn from_settings(settings: &Value) -> Self {
        let number = |key: &str, default: u64| {
            settings
                .get(key)
                .and_then(Value::as_u64)
                .filter(|value| *value > 0)
                .unwrap_or(default)
        };
        Self {
            request_timeout: number("image_block_request_timeout", 150_000),
            response_delay: settings
                .get("image_block_response_delay")
                .and_then(Value::as_u64)
                .unwrap_or(250),
            base_size: number("default_maximum_data_size", 50),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtaCheckResult {
    pub available: bool,
    pub current: OtaCurrentImage,
    pub available_meta: Option<OtaImageMeta>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OtaImageBlockPayload {
    pub status: u8,
    pub manufacturer_code: u16,
    pub image_type: u16,
    pub file_version: u32,
    pub file_offset: u32,
    pub data_size: u32,
    pub data: Vec<u8>,
}

impl OtaImageBlockPayload {
    pub fn to_json(&self) -> Value {
        let mut object = serde_json::Map::new();
        object.insert("status".to_owned(), Value::from(self.status));
        object.insert(
            "manufacturerCode".to_owned(),
            Value::from(self.manufacturer_code),
        );
        object.insert("imageType".to_owned(), Value::from(self.image_type));
        object.insert("fileVersion".to_owned(), Value::from(self.file_version));
        object.insert("fileOffset".to_owned(), Value::from(self.file_offset));
        object.insert("dataSize".to_owned(), Value::from(self.data_size));
        object.insert("data".to_owned(), Value::from(self.data.clone()));
        Value::Object(object)
    }
}

/// Upstream `buildImageBlockPayload` (`ota.ts:345-414`).
pub fn build_image_block_payload(
    image: &OtaImage,
    request_payload: &Value,
    page_offset: u64,
    page_size: u64,
    base_data_size: u64,
) -> Result<OtaImageBlockPayload, String> {
    let manufacturer_code = request_payload
        .get("manufacturerCode")
        .and_then(Value::as_u64)
        .unwrap_or(0) as u16;
    let image_type = request_payload
        .get("imageType")
        .and_then(Value::as_u64)
        .unwrap_or(0) as u16;
    let file_version = request_payload
        .get("fileVersion")
        .and_then(Value::as_u64)
        .unwrap_or(0) as u32;
    let file_offset = request_payload
        .get("fileOffset")
        .and_then(Value::as_u64)
        .ok_or_else(|| "OTA request lacks 'fileOffset'".to_owned())?;
    let maximum_data_size = request_payload
        .get("maximumDataSize")
        .and_then(Value::as_u64);

    let mut data_size = base_data_size;
    if manufacturer_code == MANUFACTURER_INSTA_GMBH
        || manufacturer_code == MANUFACTURER_DRESDEN_ELEKTRONIK
    {
        data_size = 40;
    }
    if manufacturer_code == MANUFACTURER_LEGRAND_GROUP {
        data_size = maximum_data_size.unwrap_or(0);
    }
    if let Some(maximum_data_size) = maximum_data_size {
        // Upstream applies `Math.min` for any finite value, including zero.
        data_size = data_size.min(maximum_data_size);
    }

    let mut start = file_offset + page_offset;
    // Hack for https://github.com/Koenkk/zigbee-OTA/issues/328.
    if manufacturer_code == MANUFACTURER_LEGRAND_GROUP
        && file_offset == 50
        && maximum_data_size == Some(12)
    {
        start = 78;
        data_size = 64;
    }
    if page_size > 0 {
        data_size = data_size.min(page_size.saturating_sub(page_offset));
    }

    let total = image.total_image_size() as u64;
    let end = (start + data_size).min(total);
    if start > total {
        return Err("OTA request offset is past the image end".to_owned());
    }
    let length = end - start;
    let data = image.read_block(start as u32, length as u32)?;
    Ok(OtaImageBlockPayload {
        status: STATUS_SUCCESS,
        manufacturer_code,
        image_type,
        file_version,
        file_offset: start as u32,
        data_size: length as u32,
        data,
    })
}

/// Parse the official/override zigbee-OTA index JSON.
pub fn parse_ota_index(value: &Value) -> Result<Vec<OtaImageMeta>, String> {
    let entries = value
        .as_array()
        .ok_or_else(|| "OTA index must be an array".to_owned())?;
    entries
        .iter()
        .map(|entry| {
            let manufacturer_code = entry
                .get("manufacturerCode")
                .and_then(Value::as_u64)
                .and_then(|value| u16::try_from(value).ok())
                .ok_or_else(|| "OTA index entry lacks manufacturerCode".to_owned())?;
            let image_type = entry
                .get("imageType")
                .and_then(Value::as_u64)
                .and_then(|value| u16::try_from(value).ok())
                .ok_or_else(|| "OTA index entry lacks imageType".to_owned())?;
            let file_version = entry
                .get("fileVersion")
                .and_then(Value::as_u64)
                .and_then(|value| u32::try_from(value).ok())
                .ok_or_else(|| "OTA index entry lacks fileVersion".to_owned())?;
            let url = entry
                .get("url")
                .and_then(Value::as_str)
                .ok_or_else(|| "OTA index entry lacks url".to_owned())?
                .to_owned();
            let manufacturer_name = match entry.get("manufacturerName") {
                Some(Value::String(name)) => vec![name.clone()],
                Some(Value::Array(names)) => names
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect(),
                _ => Vec::new(),
            };
            let hardware_version_min = entry
                .get("hardwareVersionMin")
                .and_then(Value::as_u64)
                .and_then(|value| u16::try_from(value).ok());
            let hardware_version_max = entry
                .get("hardwareVersionMax")
                .and_then(Value::as_u64)
                .and_then(|value| u16::try_from(value).ok());
            Ok(OtaImageMeta {
                manufacturer_code,
                image_type,
                file_version,
                url,
                sha512: entry
                    .get("sha512")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                model_id: entry
                    .get("modelId")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                manufacturer_name,
                min_file_version: entry
                    .get("minFileVersion")
                    .and_then(Value::as_u64)
                    .and_then(|value| u32::try_from(value).ok()),
                max_file_version: entry
                    .get("maxFileVersion")
                    .and_then(Value::as_u64)
                    .and_then(|value| u32::try_from(value).ok()),
                hardware_version_min,
                hardware_version_max,
                ota_header_string: entry
                    .get("otaHeaderString")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                force: entry.get("force").and_then(Value::as_bool).unwrap_or(false),
                release_notes: entry
                    .get("releaseNotes")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
            })
        })
        .collect()
}

/// Upstream `findMatchingOtaImage` (`device.ts:1530-1580`).
pub fn find_matching_image<'a>(
    images: &'a [OtaImageMeta],
    current: &OtaCurrentImage,
    extra: &OtaExtraMetas,
    model_id: Option<&str>,
    manufacturer_name: Option<&str>,
) -> Option<&'a OtaImageMeta> {
    images.iter().find(|image| {
        image.image_type == current.image_type
            && image.manufacturer_code == current.manufacturer_code
            && image
                .min_file_version
                .is_none_or(|version| current.file_version >= version)
            && image
                .max_file_version
                .is_none_or(|version| current.file_version <= version)
            && (image.model_id.is_none()
                || image.model_id.as_deref() == model_id
                || image.model_id.as_deref() == extra.model_id.as_deref())
            && (image.manufacturer_name.is_empty()
                || manufacturer_name
                    .is_some_and(|name| image.manufacturer_name.iter().any(|entry| entry == name))
                || extra
                    .manufacturer_name
                    .as_ref()
                    .is_some_and(|name| image.manufacturer_name.iter().any(|entry| entry == name)))
            && (extra.ota_header_string.is_none()
                || image.ota_header_string.as_deref() == extra.ota_header_string.as_deref())
            && (image.hardware_version_min.is_none()
                || current
                    .hardware_version
                    .is_some_and(|version| version >= image.hardware_version_min.unwrap())
                || extra
                    .hardware_version_min
                    .is_some_and(|version| version >= image.hardware_version_min.unwrap()))
            && (image.hardware_version_max.is_none()
                || current
                    .hardware_version
                    .is_some_and(|version| version <= image.hardware_version_max.unwrap())
                || extra
                    .hardware_version_max
                    .is_some_and(|version| version <= image.hardware_version_max.unwrap()))
    })
}

/// `available` semantics from upstream `checkOta` (`device.ts:1648-1652`).
pub fn image_available(
    image: Option<&OtaImageMeta>,
    current: &OtaCurrentImage,
    downgrade: bool,
) -> bool {
    match image {
        None => false,
        Some(image) => {
            image.force
                || if downgrade {
                    current.file_version > image.file_version
                } else {
                    current.file_version < image.file_version
                }
        }
    }
}

fn hex_digest(bytes: &[u8]) -> String {
    hex_digest_bytes(Sha512::digest(bytes))
}

fn hex_digest_bytes(digest: impl AsRef<[u8]>) -> String {
    let digest = digest.as_ref();
    let mut text = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(text, "{byte:02x}");
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn fixture(name: &str) -> Option<PathBuf> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../.upstream/zigbee-herdsman/test/data")
            .join(name);
        path.is_file().then_some(path)
    }

    #[test]
    fn parses_upstream_ota_fixtures() {
        for name in [
            "zbminir2_v1.0.8.ota",
            "manuf-tags-tradfri-cv-cct-unified_release_prod_v587757105_33e34452-9267-4665-bc5a-844c8f61f063.ota",
            "padded-tretakt_smart_plug_soc-0x1100-2.4.25-prod.ota.ota.signed",
            "telink-aes-A60_RGBW_T-0x00B6-0x03483712-MF_DIS.OTA",
        ] {
            let Some(path) = fixture(name) else { continue };
            let bytes = std::fs::read(&path).unwrap();
            let firmware = OtaFirmware::from_bytes(bytes, None).unwrap();
            let image =
                parse_ota_firmware(firmware).unwrap_or_else(|error| panic!("{name}: {error}"));
            assert_eq!(
                image.header.ota_upgrade_file_identifier,
                UPGRADE_FILE_IDENTIFIER
            );
            assert!(image.header.total_image_size > 0);
            assert!(!image.elements.is_empty(), "{name}");
            let block = image.read_block(0, 16).unwrap();
            assert_eq!(block.len(), 16);
        }
    }

    #[test]
    fn parses_fixture_from_file_without_loading() {
        let Some(path) = fixture("zbminir2_v1.0.8.ota") else {
            return;
        };
        let firmware = OtaFirmware::from_file(&path, None).unwrap();
        assert!(firmware.path().is_some());
        let image = parse_ota_firmware(firmware).unwrap();
        assert!(image.header.total_image_size > 0);
        assert!(!image.elements.is_empty());
        let all = image.read_block(0, image.header.total_image_size).unwrap();
        assert_eq!(all.len(), image.header.total_image_size as usize);
    }

    #[test]
    fn rejects_invalid_or_truncated_images() {
        assert!(parse_ota_image(&[]).is_err());
        let mut bytes = vec![0u8; 64];
        bytes[0..4].copy_from_slice(&UPGRADE_FILE_IDENTIFIER_BUF);
        bytes[6..8].copy_from_slice(&56u16.to_le_bytes());
        bytes[52..56].copy_from_slice(&100u32.to_le_bytes());
        assert!(parse_ota_image(&bytes).is_err());
    }

    #[test]
    fn sha512_validation_detects_tampering() {
        let bytes = vec![1u8, 2, 3, 4, 5];
        let hash = hex_digest(&bytes);
        assert!(validate_firmware(&bytes, Some(&hash)).is_err()); // no magic
        let mut firmware = UPGRADE_FILE_IDENTIFIER_BUF.to_vec();
        firmware.extend_from_slice(&[9, 8, 7]);
        let hash = hex_digest(&firmware);
        assert_eq!(validate_firmware(&firmware, Some(&hash)).unwrap(), firmware);
        assert!(OtaFirmware::from_bytes(firmware.clone(), Some(&hash)).is_ok());
        let mut bad = firmware.clone();
        bad[6] ^= 1;
        assert!(validate_firmware(&bad, Some(&hash)).is_err());
        assert!(OtaFirmware::from_bytes(bad, Some(&hash)).is_err());
        // Magic may be preceded by a manufacturer header; the whole file is hashed.
        let mut prefixed = vec![0xaa, 0xbb];
        prefixed.extend_from_slice(&firmware);
        let hash = hex_digest(&prefixed);
        assert!(validate_firmware(&prefixed, Some(&hash)).is_ok());
    }

    #[test]
    fn index_matching_respects_manufacturer_image_and_versions() {
        let meta = OtaImageMeta {
            manufacturer_code: 0x1234,
            image_type: 0x5678,
            file_version: 10,
            url: "https://example.invalid/fw.ota".to_owned(),
            sha512: None,
            model_id: Some("TS0601".to_owned()),
            manufacturer_name: vec!["_TZE200_locansqn".to_owned()],
            min_file_version: None,
            max_file_version: None,
            hardware_version_min: None,
            hardware_version_max: None,
            ota_header_string: None,
            force: false,
            release_notes: None,
        };
        let current = OtaCurrentImage {
            manufacturer_code: 0x1234,
            image_type: 0x5678,
            file_version: 9,
            hardware_version: None,
        };
        let extra = OtaExtraMetas::default();
        assert!(find_matching_image(
            &[meta.clone()],
            &current,
            &extra,
            Some("TS0601"),
            Some("_TZE200_locansqn")
        )
        .is_some());
        assert!(find_matching_image(
            &[meta.clone()],
            &current,
            &extra,
            Some("TS0601"),
            Some("other")
        )
        .is_none());
        assert!(image_available(Some(&meta), &current, false));
        let newer = OtaCurrentImage {
            file_version: 11,
            ..current
        };
        assert!(!image_available(Some(&meta), &newer, false));
        assert!(image_available(Some(&meta), &newer, true));
    }

    #[test]
    fn block_payload_respects_manufacturer_quirks_and_page_size() {
        let Some(path) = fixture("zbminir2_v1.0.8.ota") else {
            return;
        };
        let image = parse_ota_image(&std::fs::read(path).unwrap()).unwrap();
        let total = image.total_image_size();

        let request = serde_json::json!({
            "manufacturerCode": 0x1234,
            "imageType": image.header.image_type,
            "fileVersion": image.header.file_version,
            "fileOffset": 0,
            "maximumDataSize": 60,
        });
        let block = build_image_block_payload(&image, &request, 0, 0, 50).unwrap();
        assert_eq!(block.data_size, 50);
        assert_eq!(block.file_offset, 0);
        assert_eq!(block.data.len(), 50);

        let insta = serde_json::json!({
            "manufacturerCode": MANUFACTURER_INSTA_GMBH,
            "fileOffset": 0,
            "maximumDataSize": 64,
        });
        assert_eq!(
            build_image_block_payload(&image, &insta, 0, 0, 50)
                .unwrap()
                .data_size,
            40
        );

        let legrand = serde_json::json!({
            "manufacturerCode": MANUFACTURER_LEGRAND_GROUP,
            "fileOffset": 50,
            "maximumDataSize": 12,
        });
        let block = build_image_block_payload(&image, &legrand, 0, 0, 50).unwrap();
        assert_eq!(block.file_offset, 78);
        assert_eq!(block.data_size, 64);

        let page = serde_json::json!({"fileOffset": 0, "maximumDataSize": 50});
        let block = build_image_block_payload(&image, &page, 40, 50, 50).unwrap();
        assert_eq!(block.file_offset, 40);
        assert_eq!(block.data_size, 10);

        let end = serde_json::json!({"fileOffset": total - 3, "maximumDataSize": 50});
        let block = build_image_block_payload(&image, &end, 0, 0, 50).unwrap();
        assert_eq!(block.data_size, 3);
    }
}
