//! zigbee2mqtt's Touchlink requests (`extension/bridge.ts`): `touchlink/scan`,
//! `touchlink/identify` and `touchlink/factory_reset`, run by the core
//! ([`zigbee::Zigbee::touchlink_scan`], ..).

use serde::{Deserialize, Serialize};
use serde_json::Value as Json;

use super::Result;
use super::payload::parse;
use super::router::{Request, Routes, route};
use crate::Bridge;
use crate::error::ApiError;
use protocol::js;
use protocol::types::Ieee;

pub(super) const TOUCHLINK_REQUESTS: Routes = &[
    ("touchlink/scan", route::<Scan>),
    ("touchlink/identify", route::<Identify>),
    ("touchlink/factory_reset", route::<FactoryReset>),
];

#[derive(Deserialize)]
struct Scan(serde::de::IgnoredAny);

/// A device on a channel, as the request gave them; the response echoes them as they were.
#[derive(Deserialize, Serialize)]
struct Target {
    ieee_address: Json,
    channel: Json,
}

#[derive(Deserialize)]
#[serde(transparent)]
struct Identify(Target);

/// The device to reset, or anything else (no payload): the first device found.
#[derive(Deserialize)]
#[serde(transparent)]
struct FactoryReset(Json);

#[derive(Serialize)]
struct ScanResponse {
    found: Vec<Found>,
}

#[derive(Serialize)]
struct Found {
    ieee_address: Ieee,
    channel: u8,
}

/// `{}`, or the device that was reset.
#[derive(Serialize)]
#[serde(untagged)]
enum ResetResponse {
    Target(Target),
    First {},
}

impl Target {
    /// What herdsman can send to: an IEEE address and a channel (a number or numeric text,
    /// which herdsman's adapters coerce).
    fn parse(&self) -> Result<(Ieee, u8)> {
        let ieee = (self.ieee_address.as_str()).and_then(Ieee::parse_exact);
        let channel = match &self.channel {
            Json::Number(n) => n.as_u64(),
            Json::String(s) => s.trim().parse().ok(),
            _ => None,
        };
        match (ieee, channel.and_then(|c| u8::try_from(c).ok())) {
            (Some(ieee), Some(channel)) => Ok((ieee, channel)),
            _ => Err(ApiError::InvalidPayload),
        }
    }

    /// `'<ieee>' on channel <channel>`, as zigbee2mqtt interpolates them.
    fn describe(&self) -> String {
        let (ieee, channel) = (js::string(&self.ieee_address), js::string(&self.channel));
        format!("'{ieee}' on channel {channel}")
    }
}

impl Request for Scan {
    type Response = ScanResponse;

    async fn handle(self, b: &Bridge) -> Result<ScanResponse> {
        tracing::info!("Start Touchlink scan");
        let found = b.app.zigbee().touchlink_scan().await?;
        let found = (found.into_iter())
            .map(|d| Found {
                ieee_address: d.ieee,
                channel: d.channel,
            })
            .collect();
        tracing::info!("Finished Touchlink scan");
        Ok(ScanResponse { found })
    }
}

impl Request for Identify {
    type Response = Target;

    async fn handle(self, b: &Bridge) -> Result<Target> {
        let target = self.0;
        let (ieee, channel) = target.parse()?;
        tracing::info!("Start Touchlink identify of {}", target.describe());
        b.app.zigbee().touchlink_identify(ieee, channel).await?;
        Ok(target)
    }
}

impl Request for FactoryReset {
    type Response = ResetResponse;

    async fn handle(self, b: &Bridge) -> Result<ResetResponse> {
        let zigbee = b.app.zigbee();
        let (reset, response) = match parse::<Target>(&self.0) {
            Ok(target) => {
                let (ieee, channel) = target.parse()?;
                tracing::info!("Start Touchlink factory reset of {}", target.describe());
                let reset = zigbee.touchlink_factory_reset(ieee, channel).await?;
                (reset, ResetResponse::Target(target))
            }
            Err(_) => {
                tracing::info!("Start Touchlink factory reset of first found device");
                let reset = zigbee.touchlink_factory_reset_first().await?;
                (reset, ResetResponse::First {})
            }
        };
        if !reset {
            tracing::error!("Failed to factory reset device through Touchlink");
            return Err(ApiError::TouchlinkResetFailed);
        }
        tracing::info!("Successfully factory reset device through Touchlink");
        Ok(response)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn target(payload: Json) -> Result<(Ieee, u8)> {
        parse::<Target>(&payload)?.parse()
    }

    #[test]
    fn a_target_needs_an_ieee_address_and_a_channel() {
        let ieee = Ieee(0x0017_8801_0000_000a);
        let ok = json!({"ieee_address": "0x001788010000000a", "channel": 15});
        assert_eq!(target(ok).unwrap(), (ieee, 15));
        let text = json!({"ieee_address": "0x001788010000000a", "channel": "15"});
        assert_eq!(target(text).unwrap(), (ieee, 15));
        for bad in [
            json!({"ieee_address": "0x001788010000000a"}),
            json!({"channel": 11}),
            json!({"ieee_address": "plug", "channel": 11}),
            json!({"ieee_address": "0x001788010000000a", "channel": 300}),
            json!({"ieee_address": "0x001788010000000a", "channel": null}),
            json!("0x001788010000000a"),
        ] {
            assert!(
                matches!(target(bad.clone()), Err(ApiError::InvalidPayload)),
                "{bad}"
            );
        }
    }

    #[test]
    fn responses_echo_the_request() {
        let given = json!({"ieee_address": "0x001788010000000a", "channel": "15"});
        let t: Target = parse(&given).unwrap();
        assert_eq!(t.describe(), "'0x001788010000000a' on channel 15");
        assert_eq!(
            serde_json::to_value(ResetResponse::Target(t)).unwrap(),
            given
        );
        let first = serde_json::to_value(ResetResponse::First {}).unwrap();
        assert_eq!(first, json!({}));
        let found = ScanResponse {
            found: vec![Found {
                ieee_address: Ieee(0x0017_8801_0000_000a),
                channel: 11,
            }],
        };
        assert_eq!(
            serde_json::to_value(found).unwrap(),
            json!({"found": [{"ieee_address": "0x001788010000000a", "channel": 11}]})
        );
    }
}
