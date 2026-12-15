//! A fingerprint as a script writes it (`fingerprint: [#{ model_id, manufacturer_name, .. }]`),
//! read from an evaluated script (a Rhai map). The build writes the bundled scripts' fingerprints
//! as static data instead (`registry::literal`).

use anyhow::{Result, anyhow};
use serde::Deserialize;

use crate::{Fingerprint, FingerprintEndpoint, IeeePattern};

/// herdsman-converters' `Fingerprint` fields, by their script names. A misspelt key is an error,
/// as it would match every device.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ScriptFingerprint {
    model_id: Option<String>,
    manufacturer_name: Option<String>,
    /// `EndDevice`, `Router`
    #[serde(rename = "type")]
    device_type: Option<String>,
    app_version: Option<u64>,
    sw_build_id: Option<String>,
    manufacturer_id: Option<u16>,
    date_code: Option<String>,
    hardware_version: Option<u64>,
    stack_version: Option<u64>,
    zcl_version: Option<u64>,
    power_source: Option<String>,
    ieee_addr: Option<String>,
    endpoints: Option<Vec<ScriptEndpoint>>,
    #[serde(default)]
    priority: i64,
}

/// `endpoints: [#{ id, profile_id, device_id, input_clusters, output_clusters }]`
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct ScriptEndpoint {
    id: Option<u8>,
    profile_id: Option<u16>,
    device_id: Option<u16>,
    input_clusters: Option<Vec<u16>>,
    output_clusters: Option<Vec<u16>>,
}

impl TryFrom<ScriptFingerprint> for Fingerprint {
    type Error = anyhow::Error;

    fn try_from(f: ScriptFingerprint) -> Result<Self> {
        Ok(Self {
            model_id: f.model_id.map(Into::into),
            manufacturer_name: f.manufacturer_name.map(Into::into),
            device_type: f.device_type.map(|t| t.parse()).transpose()?,
            application_version: f.app_version,
            software_build_id: f.sw_build_id.map(Into::into),
            manufacturer_id: f.manufacturer_id,
            date_code: f.date_code.map(Into::into),
            hardware_version: f.hardware_version,
            stack_version: f.stack_version,
            zcl_version: f.zcl_version,
            power_source: f.power_source.map(Into::into),
            ieee_addr: (f.ieee_addr.map(IeeePattern::try_from).transpose())
                .map_err(|e| anyhow!(e))?,
            endpoints: f.endpoints.map(|eps| {
                (eps.into_iter())
                    .map(|e| FingerprintEndpoint {
                        id: e.id,
                        profile_id: e.profile_id,
                        device_id: e.device_id,
                        input_clusters: e.input_clusters.map(Into::into),
                        output_clusters: e.output_clusters.map(Into::into),
                    })
                    .collect::<Vec<_>>()
                    .into()
            }),
            priority: f.priority,
        })
    }
}

/// The fingerprints of a script's list.
pub(crate) fn fingerprints(items: Vec<ScriptFingerprint>) -> Result<Vec<Fingerprint>> {
    items.into_iter().map(Fingerprint::try_from).collect()
}

/// The fingerprints of an evaluated script's list (`fingerprint: [..]`).
pub(super) fn from_rhai(items: rhai::Array) -> Result<Vec<Fingerprint>> {
    let items = rhai::Dynamic::from_array(items);
    let items: Vec<ScriptFingerprint> =
        rhai::serde::from_dynamic(&items).map_err(|e| anyhow!("fingerprint: {e}"))?;
    fingerprints(items)
}
