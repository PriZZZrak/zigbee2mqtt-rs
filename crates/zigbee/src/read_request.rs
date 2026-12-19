//! Read requests a device sends to the coordinator (zigbee-herdsman `Device.onZclData`, `read`):
//! genTime is answered with the coordinator's time (or a definition's `customTimeResponse`),
//! genBasic with the spec defaults (or a definition's custom genBasic `default`s), anything else
//! with UNSUPPORTED_ATTRIBUTE. A definition's `customReadResponse` comes first.

use std::sync::Arc;

use serde_json::{Value as Json, json};

use super::Zigbee;
use devices::{CustomCluster, CustomReadResponse, Definition, DefinitionBody};
use model::time_service::time_attributes;
use protocol::zcl::{self, Frame, cmd, dt};

const GEN_BASIC: u16 = 0x0000;
const GEN_TIME: u16 = 0x000a;
const UNSUPPORTED_ATTRIBUTE: u8 = 0x86;

/// `(id, data type, default)` of the genBasic attributes with a default in the spec.
fn basic_default(id: u16) -> Option<(u8, Json)> {
    Some(match id {
        0x0000 => (dt::UINT8, json!(8)),
        0x0001..=0x0003 => (dt::UINT8, json!(0)),
        0x0004..=0x0006 | 0x000b..=0x000e | 0x0010 | 0x4000 => (dt::CHAR_STR, json!("")),
        0x0007..=0x0009 => (dt::ENUM8, json!(255)),
        0x000a => (dt::OCTET_STR, json!([])),
        0x0011 => (dt::ENUM8, json!(0)),
        0x0012 => (dt::BOOL, json!(1)),
        0x0013 | 0x0014 => (dt::BITMAP8, json!(0)),
        _ => return None,
    })
}

/// The genTime attribute `id`, `None` when the cluster has no such attribute.
fn time_value(id: u16) -> Option<(u8, Json)> {
    let t = time_attributes();
    Some(match id {
        0x0000 => (dt::UTC, json!(t.time)),
        0x0001 => (dt::BITMAP8, json!(t.time_status)),
        0x0002 => (dt::INT32, json!(t.time_zone)),
        0x0003 => (dt::UINT32, json!(t.dst_start)),
        0x0004 => (dt::UINT32, json!(t.dst_end)),
        0x0005 => (dt::INT32, json!(t.dst_shift)),
        0x0006 => (dt::UINT32, json!(t.standard_time)),
        0x0007 => (dt::UINT32, json!(t.local_time)),
        0x0008 => (dt::UTC, json!(t.last_set_time)),
        0x0009 => (dt::UTC, json!(t.valid_until_time)),
        _ => return None,
    })
}

/// Attribute ID → its data type and value, `None` for one that isn't supported.
type Answers = Vec<(u16, Option<(u8, Json)>)>;

/// herdsman `device.customReadResponse`: the attributes answered whatever was asked (as herdsman
/// does), or `None` for a request it doesn't handle.
fn custom_response(
    custom: CustomReadResponse,
    cluster: u16,
    attributes: &[u16],
) -> Option<Answers> {
    // `value` of a genBasic version, alone, when the request asks for it
    let basic = |id: u16, value: u8| {
        (cluster == GEN_BASIC && attributes.contains(&id))
            .then(|| vec![(id, Some((dt::UINT8, json!(value))))])
    };
    match custom {
        CustomReadResponse::ZclVersion => basic(0x0000, 1),
        CustomReadResponse::AppVersion => basic(0x0001, 99),
        _ => (cluster == GEN_TIME).then(|| custom_time(custom)),
    }
}

/// `customTimeResponse(start)`.
fn custom_time(start: CustomReadResponse) -> Answers {
    let now = chrono::Utc::now();
    let offset = i64::from(chrono::Local::now().offset().local_minus_utc());
    match start {
        CustomReadResponse::Unix => {
            let time = now.timestamp();
            vec![
                (0x0000, Some((dt::UTC, json!(time)))),
                (0x0007, Some((dt::UINT32, json!(time + offset)))),
            ]
        }
        CustomReadResponse::Local2000 => {
            let seconds = now.timestamp() - zcl::UTC_EPOCH;
            vec![(0x0000, Some((dt::UTC, json!(seconds + offset))))]
        }
        // `{time, timeZone, localTime, dstStart: 0, dstEnd: 0, dstShift}` in this order
        CustomReadResponse::ZeroDst => {
            let t = time_attributes();
            vec![
                (0x0000, Some((dt::UTC, json!(t.time)))),
                (0x0002, Some((dt::INT32, json!(t.time_zone)))),
                (0x0007, Some((dt::UINT32, json!(t.local_time)))),
                (0x0003, Some((dt::UINT32, json!(0)))),
                (0x0004, Some((dt::UINT32, json!(0)))),
                (0x0005, Some((dt::INT32, json!(t.dst_shift)))),
            ]
        }
        CustomReadResponse::ZclVersion | CustomReadResponse::AppVersion => vec![],
    }
}

/// The genBasic attribute `id` as a definition's custom genBasic declares it (herdsman's
/// `addCustomCluster` extends the table's attributes): its `default`, or none. `None` when it
/// declares no such attribute.
fn custom_basic(custom: &[CustomCluster], id: u16) -> Option<Option<(u8, Json)>> {
    let attribute = (custom.iter().rev())
        .filter(|c| c.id == GEN_BASIC)
        .find_map(|c| {
            c.attributes
                .iter()
                .find(|a| a.id == id && a.manufacturer_code.is_none())
        })?;
    Some((attribute.default.clone()).map(|default| (attribute.data_type, default)))
}

/// The read response records for `attributes` of `cluster`, for a device of `def`.
fn records(cluster: u16, attributes: &[u16], def: Option<&DefinitionBody>) -> Answers {
    let response = def.and_then(|d| d.read_response);
    if let Some(records) = response.and_then(|r| custom_response(r, cluster, attributes)) {
        return records;
    }
    let custom = def.map_or(&[][..], |d| &d.custom_clusters);
    attributes
        .iter()
        .map(|&id| {
            let value = match cluster {
                GEN_TIME => time_value(id),
                GEN_BASIC => custom_basic(custom, id).unwrap_or_else(|| basic_default(id)),
                _ => None,
            };
            (id, value)
        })
        .collect()
}

fn encode(records: &[(u16, Option<(u8, Json)>)]) -> Vec<u8> {
    let mut out = vec![];
    for (id, value) in records {
        let start = out.len();
        out.extend_from_slice(&id.to_le_bytes());
        match value {
            Some((data_type, v)) => {
                out.push(0);
                out.push(*data_type);
                if zcl::write_value(&mut out, *data_type, v).is_err() {
                    out.truncate(start);
                    out.extend_from_slice(&id.to_le_bytes());
                    out.push(UNSUPPORTED_ATTRIBUTE);
                }
            }
            None => out.push(UNSUPPORTED_ATTRIBUTE),
        }
    }
    out
}

impl Zigbee {
    /// Answers a read request of `nwk` (no default response: read has a response command).
    pub(super) fn answer_read_request(
        self: &Arc<Self>,
        nwk: u16,
        endpoint: u8,
        cluster: u16,
        request: &Frame,
        def: Option<&Definition>,
    ) {
        let attributes: Vec<u16> = request
            .payload
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        let response = Frame {
            header: zcl::Header {
                cluster_specific: false,
                manufacturer_code: None,
                server_to_client: true,
                disable_default_response: true,
                seq: request.header.seq,
                command: cmd::READ_RSP,
            },
            payload: encode(&records(cluster, &attributes, def.map(|d| &*d.body))),
        };
        let this = self.clone();
        self.tasks.spawn(async move {
            if let Err(e) = this.send_frame(nwk, endpoint, cluster, &response).await {
                tracing::error!("Read response to {nwk:#06x} failed ({e})");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use devices::CustomAttribute;

    #[test]
    fn unsupported_and_basic_defaults() {
        // genBasic zclVersion (8) and an unknown attribute
        let r = records(GEN_BASIC, &[0x0000, 0x00ff], None);
        assert_eq!(
            encode(&r),
            vec![0x00, 0x00, 0x00, dt::UINT8, 8, 0xff, 0x00, 0x86]
        );
        // other clusters: unsupported
        assert_eq!(encode(&records(0x0006, &[0x0000], None)), vec![0, 0, 0x86]);
        // genTime time is UTC (4 bytes) since 2000
        let t = records(GEN_TIME, &[0x0000], None);
        assert_eq!(encode(&t).len(), 2 + 1 + 1 + 4);
        let time = |start| DefinitionBody {
            read_response: Some(start),
            ..DefinitionBody::default()
        };
        // customTimeResponse("1970_UTC"): time and localTime whatever is asked
        let c = records(GEN_TIME, &[0x0001], Some(&time(CustomReadResponse::Unix)));
        assert_eq!(c.iter().map(|(id, _)| *id).collect::<Vec<_>>(), vec![0, 7]);
        // Bosch handleZclVersionReadRequest: zclVersion 1 alone when it is asked for, whatever
        // else is; other requests as usual
        let bosch = time(CustomReadResponse::ZclVersion);
        assert_eq!(
            encode(&records(GEN_BASIC, &[0x0004, 0x0000], Some(&bosch))),
            vec![0x00, 0x00, 0x00, dt::UINT8, 1]
        );
        let name = encode(&records(GEN_BASIC, &[0x0004], Some(&bosch)));
        assert_eq!(name, vec![0x04, 0x00, 0x00, dt::CHAR_STR, 0]);
        assert_eq!(records(GEN_TIME, &[0x0000], Some(&bosch)).len(), 1);
        // IKEA handleAppVersionReadRequest: appVersion 99
        let ikea = time(CustomReadResponse::AppVersion);
        assert_eq!(
            encode(&records(GEN_BASIC, &[0x0000, 0x0001], Some(&ikea))),
            vec![0x01, 0x00, 0x00, dt::UINT8, 99]
        );
        assert_eq!(
            encode(&records(GEN_BASIC, &[0x0000], Some(&ikea))),
            vec![0x00, 0x00, 0x00, dt::UINT8, 8]
        );
        // swvznGenTimeCompatResponse: time, timeZone, localTime, dstStart 0, dstEnd 0, dstShift
        let z = records(
            GEN_TIME,
            &[0x0000],
            Some(&time(CustomReadResponse::ZeroDst)),
        );
        assert_eq!(
            z.iter().map(|(id, _)| *id).collect::<Vec<_>>(),
            vec![0, 2, 7, 3, 4, 5]
        );
        assert_eq!(
            (&z[3].1, &z[4].1),
            (&Some((dt::UINT32, json!(0))), &Some((dt::UINT32, json!(0))))
        );
    }

    /// Salus' `addGatewayBasic`: a custom genBasic whose manufacturerName and modelId have
    /// a `default` ("Computime", "SAU2AG1"); the other attributes keep the spec's defaults, an
    /// attribute declared without a default is unsupported.
    #[test]
    fn custom_basic_defaults() {
        let attribute = |id, name, default: Option<&str>| CustomAttribute {
            max_len: Some(32),
            default: default.map(|d| json!(d)),
            ..CustomAttribute::new(id, name, dt::CHAR_STR)
        };
        let basic = CustomCluster {
            attributes: vec![
                attribute(0x0004, "manufacturerName", Some("Computime")),
                attribute(0x0005, "modelId", Some("SAU2AG1")),
                attribute(0x4000, "swBuildId", None),
            ],
            ..CustomCluster::new(GEN_BASIC, "genBasic", &[], None)
        };
        let def = DefinitionBody {
            custom_clusters: vec![basic],
            ..DefinitionBody::default()
        };
        let r = records(GEN_BASIC, &[0x0004, 0x0005, 0x0000, 0x4000], Some(&def));
        let mut expected = vec![0x04, 0x00, 0x00, dt::CHAR_STR, 9];
        expected.extend_from_slice(b"Computime");
        expected.extend([0x05, 0x00, 0x00, dt::CHAR_STR, 7]);
        expected.extend_from_slice(b"SAU2AG1");
        expected.extend([0x00, 0x00, 0x00, dt::UINT8, 8, 0x00, 0x40, 0x86]);
        assert_eq!(encode(&r), expected);
    }
}
