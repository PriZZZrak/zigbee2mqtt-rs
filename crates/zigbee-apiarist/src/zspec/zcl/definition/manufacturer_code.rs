// Original: .upstream/zigbee-herdsman/src/zspec/zcl/definition/manufacturerCode.ts

/// Upstream `ManufacturerCode` values used by the ported tests.
#[allow(non_camel_case_types)]
pub mod ManufacturerCode {
    pub const S3C: u16 = 0x102b;
    pub const LEGRAND_GROUP: u16 = 0x1021;
    /// Upstream `DRESDEN_ELEKTRONIK_INGENIEURTECHNIK_GMBH` (OTA block quirk).
    pub const DRESDEN_ELEKTRONIK_INGENIEURTECHNIK_GMBH: u16 = 0x1135;
    /// Upstream `INSTA_GMBH` (OTA block quirk).
    pub const INSTA_GMBH: u16 = 0x117a;
    /// Upstream `ROBERT_BOSCH_GMBH` (long OTA request timeout).
    pub const ROBERT_BOSCH_GMBH: u16 = 0x1209;
    /// Upstream `SHENZHEN_COOLKIT_TECHNOLOGY_CO_LTD` (long OTA end timeout).
    pub const SHENZHEN_COOLKIT_TECHNOLOGY_CO_LTD: u16 = 0x1286;
    pub const AAC_TECHNOLOGIES_HOLDING: u16 = 0x10f8;
    pub const BOSCH_SECURITY_SYSTEMS_INC: u16 = 0x1133;
    pub const LUMI_UNITED_TECHOLOGY_LTD_SHENZHEN: u16 = 0x115f;
    pub const DSR_CORPORATION: u16 = 0x1234;
}
