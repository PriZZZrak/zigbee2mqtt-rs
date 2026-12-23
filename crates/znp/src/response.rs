//! Typed synchronous responses (SRSP data) of the requests whose answer is
//! more than a status byte.

use zigbee_primitives::wire::Reader;

use crate::ids;
use crate::message::DecodeError;

/// `SYS_VERSION`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version {
    /// Transport revision.
    pub transport: u8,
    /// Product ([`ids::product`]).
    pub product: u8,
    /// Major release.
    pub major: u8,
    /// Minor release.
    pub minor: u8,
    /// Maintenance release.
    pub maint: u8,
    /// Firmware build, usually a date such as 20230507.
    pub revision: Option<u32>,
}

impl Version {
    /// Parse the response.
    pub fn parse(data: &[u8]) -> Result<Version, DecodeError> {
        let mut r = Reader::new(data);
        Ok(Version {
            transport: r.u8()?,
            product: r.u8()?,
            major: r.u8()?,
            minor: r.u8()?,
            maint: r.u8()?,
            revision: if r.remaining() >= 4 {
                Some(r.u32()?)
            } else {
                None
            },
        })
    }

    /// Z-Stack 3.0.x or 3.x.0.
    pub fn is_supported(&self) -> bool {
        matches!(
            self.product,
            ids::product::ZSTACK_3X0 | ids::product::ZSTACK_30X
        )
    }

    /// Extended NV tables (3.x.0) rather than legacy items (3.0.x).
    pub fn has_extended_nv(&self) -> bool {
        self.product == ids::product::ZSTACK_3X0
    }

    /// `3.30.00.20230507`-style text.
    pub fn firmware(&self) -> String {
        match self.revision {
            Some(rev) => format!("{}.{}.{}.{rev}", self.major, self.minor, self.maint),
            None => format!("{}.{}.{}", self.major, self.minor, self.maint),
        }
    }
}

/// `UTIL_GET_DEVICE_INFO`: the coordinator's address and state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceInfo {
    /// The coordinator's IEEE address.
    pub ieee: u64,
    /// The network address.
    pub nwk: u16,
    /// The device state ([`ids::state`]).
    pub state: u8,
}

impl DeviceInfo {
    /// Parse the response: status, IEEE address, network address, device
    /// type, device state, then the associated devices (not read).
    pub fn parse(data: &[u8]) -> Result<DeviceInfo, DecodeError> {
        let mut r = Reader::new(data);
        r.u8()?;
        let ieee = r.u64()?;
        let nwk = r.u16()?;
        r.u8()?;
        Ok(DeviceInfo {
            ieee,
            nwk,
            state: r.u8()?,
        })
    }
}

/// `ZDO_EXT_NWK_INFO`: the parameters of the network the coordinator runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NetworkInfo {
    /// The device state ([`ids::state`]).
    pub state: u8,
    /// The PAN id.
    pub pan_id: u16,
    /// The extended PAN id in configuration order (most significant byte
    /// first), as `configuration.yaml` and the coordinator backup write it.
    pub extended_pan_id: [u8; 8],
    /// The channel.
    pub channel: u8,
}

impl NetworkInfo {
    /// Parse the response: network address, device state, PAN id, parent
    /// address, extended PAN id, parent IEEE address, channel.
    pub fn parse(data: &[u8]) -> Result<NetworkInfo, DecodeError> {
        let mut r = Reader::new(data);
        r.u16()?;
        let state = r.u8()?;
        let pan_id = r.u16()?;
        r.u16()?;
        let mut extended_pan_id: [u8; 8] = r.array()?;
        extended_pan_id.reverse();
        r.bytes(8)?;
        Ok(NetworkInfo {
            state,
            pan_id,
            extended_pan_id,
            channel: r.u8()?,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_responses_are_errors() {
        assert!(DeviceInfo::parse(&[0x00; 12]).is_err());
        assert!(NetworkInfo::parse(&[0x00; 23]).is_err());
        assert!(Version::parse(&[0x02, 0x01, 0x02, 0x07]).is_err());
    }
}
