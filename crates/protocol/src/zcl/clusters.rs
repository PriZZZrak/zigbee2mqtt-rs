//! Cluster table (zigbee-herdsman's cluster definitions) and name resolution,
//! including the per definition custom clusters.

use std::borrow::Cow;
use std::sync::LazyLock;

use indexmap::IndexMap;
use serde_json::value::RawValue;
use serde_json::{Map, Value as Json};

use super::commands::Command;
use super::dt;
use super::restrictions::{AttributeRules, Restrictions};

pub struct Attribute {
    pub id: u16,
    pub name: String,
    pub data_type: u8,
    /// Manufacturer specific attribute of a standard cluster
    pub manufacturer_code: Option<u16>,
    /// What herdsman checks of it, read once from the table (`None` for `manuSpecificLumi`'s,
    /// which herdsman's table doesn't have)
    rules: Option<AttributeRules>,
}

pub struct Cluster {
    pub id: u16,
    pub name: String,
    pub attributes: Vec<Attribute>,
}

/// zigbee-herdsman's `Zcl.Clusters` and herdsman-converters' `ACTIONS` names (generated from
/// zigbee-herdsman 11.3.0 / zigbee-herdsman-converters 26.139.0): the table zigbee2mqtt publishes as
/// `bridge/definitions`.
static HERDSMAN_JSON: &str = include_str!("herdsman_clusters.json");

/// The `clusters` and `actions` sections of [`HERDSMAN_JSON`] as slices of the embedded text:
/// `bridge/definitions` is spliced together from them, nothing of the (large) table is parsed
/// into a [`Json`] tree and kept.
#[derive(serde::Deserialize)]
pub struct HerdsmanRaw {
    #[serde(borrow)]
    pub clusters: &'static RawValue,
    #[serde(borrow)]
    pub actions: &'static RawValue,
}

pub static HERDSMAN: LazyLock<HerdsmanRaw> =
    LazyLock::new(|| serde_json::from_str(HERDSMAN_JSON).expect("herdsman_clusters.json"));

/// The attributes and commands of a cluster of herdsman's table as the table writes them, by
/// name: a custom cluster named like it extends it (herdsman's `addCustomCluster`), and
/// `bridge/definitions` publishes the two merged.
#[derive(serde::Deserialize)]
pub struct HerdsmanClusterRaw {
    #[serde(borrow, default)]
    pub attributes: IndexMap<&'static str, &'static RawValue>,
    #[serde(borrow, default)]
    pub commands: IndexMap<&'static str, &'static RawValue>,
    #[serde(borrow, default, rename = "commandsResponse")]
    pub commands_response: IndexMap<&'static str, &'static RawValue>,
}

static HERDSMAN_RAW_CLUSTERS: LazyLock<IndexMap<&'static str, HerdsmanClusterRaw>> =
    LazyLock::new(|| {
        serde_json::from_str(HERDSMAN.clusters.get()).expect("herdsman_clusters.json clusters")
    });

/// The cluster of herdsman's table named `name`, as the table writes it.
pub fn herdsman_cluster_raw(name: &str) -> Option<&'static HerdsmanClusterRaw> {
    HERDSMAN_RAW_CLUSTERS.get(name)
}

/// The fields of a herdsman cluster the codec needs (commands etc. are skipped).
#[derive(serde::Deserialize)]
struct RawCluster {
    #[serde(rename = "ID")]
    id: Option<u64>,
    attributes: Option<IndexMap<String, RawAttribute>>,
}

#[derive(serde::Deserialize)]
struct RawAttribute {
    #[serde(rename = "manufacturerCode")]
    manufacturer_code: Option<u64>,
    /// ID, type, and what herdsman checks
    #[serde(flatten)]
    rules: AttributeRules,
}

fn u16_of(v: Option<u64>) -> Option<u16> {
    v.and_then(|n| u16::try_from(n).ok())
}

fn parse_cluster(name: String, c: RawCluster) -> Option<Cluster> {
    let attributes = c
        .attributes?
        .into_iter()
        .map(|(name, a)| Attribute {
            id: a.rules.id,
            name,
            data_type: a.rules.data_type,
            manufacturer_code: u16_of(a.manufacturer_code),
            rules: Some(a.rules),
        })
        .collect();
    Some(Cluster {
        id: u16_of(c.id)?,
        name,
        attributes,
    })
}

/// The cluster table: zigbee-herdsman's clusters plus `manuSpecificLumi` (a herdsman-converters
/// custom cluster used by the Lumi converters).
pub static CLUSTERS: LazyLock<Vec<Cluster>> = LazyLock::new(|| {
    // typed and in file order (the first of two clusters / attributes sharing an ID wins)
    let raw: IndexMap<String, RawCluster> =
        serde_json::from_str(HERDSMAN.clusters.get()).expect("herdsman_clusters.json clusters");
    let mut clusters: Vec<Cluster> = raw
        .into_iter()
        .filter_map(|(n, c)| parse_cluster(n, c))
        .collect();
    clusters.push(Cluster {
        id: 0xfcc0,
        name: "manuSpecificLumi".into(),
        attributes: vec![Attribute {
            id: 0x0009,
            name: "mode".into(),
            data_type: dt::UINT8,
            manufacturer_code: None,
            rules: None,
        }],
    });
    clusters
});

/// An attribute added by herdsman-converters `deviceAddCustomCluster`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CustomAttribute {
    pub id: u16,
    pub name: String,
    pub data_type: u8,
    pub manufacturer_code: Option<u16>,
    /// herdsman's `write`: the attribute may be written by name (shown in `bridge/definitions`,
    /// checked by [`AttributeRules::process_write`])
    pub write: bool,
    /// herdsman's `report`, `scene` and `required` flags (shown in `bridge/definitions`)
    pub report: bool,
    pub scene: bool,
    pub required: bool,
    /// herdsman's `min` / `max` of the value (shown in `bridge/definitions`, checked on writes)
    pub min: Option<i64>,
    pub max: Option<i64>,
    /// herdsman's `maxLen` of a string value (shown in `bridge/devices`)
    pub max_len: Option<u32>,
    /// herdsman's `default`: the answer to a device reading the attribute of genBasic from
    /// the coordinator (`Device.onZclData`)
    pub default: Option<Json>,
}

impl CustomAttribute {
    /// A read only attribute without a manufacturer code or bounds.
    pub fn new(id: u16, name: &str, data_type: u8) -> Self {
        Self {
            id,
            name: name.into(),
            data_type,
            ..Self::default()
        }
    }

    /// What herdsman checks before writing or reading it.
    #[expect(
        clippy::cast_precision_loss,
        reason = "herdsman's bounds are JavaScript numbers"
    )]
    pub fn rules(&self) -> AttributeRules {
        AttributeRules {
            id: self.id,
            name: self.name.clone(),
            data_type: self.data_type,
            write: self.write,
            read: None,
            default: self.default.clone(),
            restrictions: Restrictions {
                min: self.min.map(|m| m as f64),
                max: self.max.map(|m| m as f64),
                max_len: self.max_len.and_then(|l| usize::try_from(l).ok()),
                ..Restrictions::default()
            },
        }
    }

    /// herdsman's `write: true`, with its `max` when given.
    #[must_use]
    pub fn writable(mut self, max: Option<i64>) -> Self {
        self.write = true;
        self.max = max;
        self
    }
}

/// herdsman-converters `deviceAddCustomCluster`: a manufacturer cluster, or extra attributes of a
/// standard cluster (same name), known only to the devices of one definition.
#[derive(Clone, Debug, PartialEq)]
pub struct CustomCluster {
    pub id: u16,
    pub name: String,
    pub attributes: Vec<CustomAttribute>,
    /// The cluster's `manufacturerCode`: the default of requests to it whose attributes carry
    /// none (and of its commands).
    pub manufacturer_code: Option<u16>,
    /// Client to server commands (herdsman `commands`); a cluster named like one of herdsman's
    /// table adds them to the table's.
    pub commands: Vec<Command>,
    /// Server to client commands (herdsman `commandsResponse`).
    pub commands_response: Vec<Command>,
}

impl CustomCluster {
    /// A cluster whose attributes `(id, name, data type)` all carry `manufacturer_code`.
    pub fn new(
        id: u16,
        name: &str,
        attributes: &[(u16, &str, u8)],
        manufacturer_code: Option<u16>,
    ) -> Self {
        Self {
            id,
            name: name.into(),
            attributes: attributes
                .iter()
                .map(|(id, name, data_type)| CustomAttribute {
                    manufacturer_code,
                    ..CustomAttribute::new(*id, name, *data_type)
                })
                .collect(),
            manufacturer_code: None,
            commands: vec![],
            commands_response: vec![],
        }
    }

    /// herdsman's `commands` and `commandsResponse`, as herdsman-converters writes them
    /// (`{name: {name, ID, parameters, response?}}`).
    ///
    /// # Panics
    /// When they aren't in herdsman's shape: they are copied from herdsman-converters' source.
    #[must_use]
    pub fn with_commands(mut self, commands: Json, commands_response: Json) -> Self {
        self.commands = Command::parse_all(commands).expect("herdsman's commands");
        self.commands_response =
            Command::parse_all(commands_response).expect("herdsman's commandsResponse");
        self
    }

    /// The cluster's own `manufacturerCode`.
    #[must_use]
    pub fn manufacturer(mut self, code: u16) -> Self {
        self.manufacturer_code = Some(code);
        self
    }
}

/// An attribute of a device's custom clusters or of herdsman's table.
#[derive(Clone, Copy)]
enum AttributeRef<'a> {
    Custom(&'a CustomAttribute),
    Table(&'static Attribute),
}

impl<'a> AttributeRef<'a> {
    fn name(&self) -> &'a str {
        match self {
            Self::Custom(a) => &a.name,
            Self::Table(a) => &a.name,
        }
    }

    /// What herdsman checks of it before writing or reading it, and of its incoming values.
    fn rules(&self) -> Option<Cow<'a, AttributeRules>> {
        match self {
            Self::Custom(a) => Some(Cow::Owned(a.rules())),
            Self::Table(a) => a.rules.as_ref().map(Cow::Borrowed),
        }
    }
}

/// Cluster / attribute name resolution for one device: its custom clusters first, then the
/// standard table (like herdsman's `Zcl.Utils.getCluster(.., device.customClusters)`).
#[derive(Clone, Copy, Default)]
pub struct Clusters<'a> {
    pub custom: &'a [CustomCluster],
}

impl<'a> Clusters<'a> {
    pub fn new(custom: &'a [CustomCluster]) -> Self {
        Self { custom }
    }

    fn custom_by_id(&self, id: u16) -> impl Iterator<Item = &'a CustomCluster> {
        self.custom.iter().filter(move |c| c.id == id)
    }

    /// herdsman `getCluster(id, manufacturerCode, customClusters)` among the custom clusters:
    /// the first with the ID, unless a later one has the frame's manufacturer code or none.
    pub(super) fn custom_for_id(
        &self,
        id: u16,
        manufacturer_code: Option<u16>,
    ) -> Option<&'a CustomCluster> {
        let mut first = None;
        for c in self.custom_by_id(id) {
            if (manufacturer_code.is_some() && c.manufacturer_code == manufacturer_code)
                || c.manufacturer_code.is_none()
            {
                return Some(c);
            }
            first.get_or_insert(c);
        }
        first
    }

    /// The manufacturer code of a request to cluster `id`: `code` (given, or that of a
    /// manufacturer specific attribute), else the custom cluster's `manufacturerCode` (that of
    /// its last definition, like herdsman's `addCustomCluster`, which replaces the earlier one).
    pub fn request_manufacturer(&self, id: u16, code: Option<u16>) -> Option<u16> {
        code.or_else(|| {
            self.custom_by_id(id)
                .last()
                .and_then(|c| c.manufacturer_code)
        })
    }

    pub fn cluster_name(&self, id: u16) -> String {
        self.custom_for_id(id, None)
            .map_or_else(|| cluster_name(id), |c| c.name.clone())
    }

    pub fn resolve_cluster(&self, name: &str) -> Option<u16> {
        self.custom
            .iter()
            .find(|c| c.name == name)
            .map(|c| c.id)
            .or_else(|| resolve_cluster(name))
    }

    /// Attribute name for a received attribute id, preferring an attribute with a matching
    /// manufacturer code.
    pub fn attribute_name(
        &self,
        cluster: u16,
        attr: u16,
        manufacturer_code: Option<u16>,
    ) -> String {
        self.find_attribute_name(cluster, attr, manufacturer_code)
            .unwrap_or_else(|| attr.to_string())
    }

    /// The name of a known attribute (herdsman `getClusterAttribute` with the device's custom
    /// clusters); `None` for an attribute neither knows.
    pub fn find_attribute_name(
        &self,
        cluster: u16,
        attr: u16,
        manufacturer_code: Option<u16>,
    ) -> Option<String> {
        self.find_attribute(cluster, attr, manufacturer_code)
            .map(|a| a.name().to_string())
    }

    /// herdsman `getClusterAttribute` by ID with the device's custom clusters: the custom
    /// attribute of the frame's manufacturer, else one without a manufacturer code, else the
    /// table's ([`find_table_attribute`]).
    fn find_attribute(
        &self,
        cluster: u16,
        attr: u16,
        manufacturer_code: Option<u16>,
    ) -> Option<AttributeRef<'a>> {
        let custom = || {
            self.custom_by_id(cluster)
                .flat_map(|c| &c.attributes)
                .filter(move |a| a.id == attr)
        };
        custom()
            .find(|a| a.manufacturer_code == manufacturer_code)
            .or_else(|| custom().find(|a| a.manufacturer_code.is_none()))
            .map(AttributeRef::Custom)
            .or_else(|| {
                find_table_attribute(cluster, attr, manufacturer_code).map(AttributeRef::Table)
            })
    }

    /// herdsman `getClusterAttribute` by name: the custom clusters' attributes over the
    /// table's.
    fn attribute_by_name(&self, cluster: u16, name: &str) -> Option<AttributeRef<'a>> {
        self.custom_by_id(cluster)
            .flat_map(|c| &c.attributes)
            .find(|a| a.name == name)
            .map(AttributeRef::Custom)
            .or_else(|| {
                let table = &cluster_by_id(cluster)?.attributes;
                table
                    .iter()
                    .find(|a| a.name == name)
                    .map(AttributeRef::Table)
            })
    }

    /// The rules herdsman checks before writing or reading the attribute `name` of `cluster`
    /// ([`Self::attribute_by_name`]); `None` for an attribute given by number, which herdsman
    /// writes as it is.
    pub fn attribute_rules(&self, cluster: u16, name: &str) -> Option<Cow<'a, AttributeRules>> {
        self.attribute_by_name(cluster, name)?.rules()
    }

    /// `(id, data type, manufacturer code)` of an attribute given by name or number.
    pub fn resolve_attribute(
        &self,
        cluster: u16,
        name: &str,
    ) -> Option<(u16, Option<u8>, Option<u16>)> {
        let custom = || self.custom_by_id(cluster).flat_map(|c| &c.attributes);
        if let Some(a) = custom().find(|a| a.name == name) {
            return Some((a.id, Some(a.data_type), a.manufacturer_code));
        }
        let (id, dt, mfr) = resolve_attribute_mfr(cluster, name)?;
        if dt.is_none()
            && let Some(a) = custom()
                .find(|a| a.id == id && a.manufacturer_code.is_none())
                .or_else(|| custom().find(|a| a.id == id))
        {
            return Some((id, Some(a.data_type), a.manufacturer_code));
        }
        Some((id, dt, mfr))
    }

    /// One attribute of a report, read response or write as herdsman's `attributeKeyValue`
    /// gives it: by name (by ID when neither the custom clusters nor the table know it), the
    /// value through [`AttributeRules::process_post_read`]. `Err` is an attribute herdsman
    /// leaves out, with its name.
    pub fn attribute_value(
        &self,
        cluster: u16,
        attr: u16,
        manufacturer_code: Option<u16>,
        value: Json,
    ) -> Result<(String, Json), (String, anyhow::Error)> {
        let Some(attribute) = self.find_attribute(cluster, attr, manufacturer_code) else {
            return Ok((attr.to_string(), value));
        };
        let name = attribute.name().to_string();
        // the rules of the attribute found by ID, not of another one with its name
        match attribute.rules() {
            Some(rules) => match rules.process_post_read(value) {
                Ok(value) => Ok((name, value)),
                Err(e) => Err((name, e)),
            },
            None => Ok((name, value)),
        }
    }

    /// The attributes of a report, read response or write by name ([`Self::attribute_value`]);
    /// `ignored` gets those herdsman leaves out.
    pub fn named_data(
        self,
        cluster: u16,
        manufacturer_code: Option<u16>,
        attrs: impl IntoIterator<Item = (u16, Json)>,
        mut ignored: impl FnMut(&str, &anyhow::Error),
    ) -> Map<String, Json> {
        attrs
            .into_iter()
            .filter_map(
                |(id, v)| match self.attribute_value(cluster, id, manufacturer_code, v) {
                    Ok(named) => Some(named),
                    Err((name, e)) => {
                        ignored(&name, &e);
                        None
                    }
                },
            )
            .collect()
    }
}

/// The cluster with `id` (herdsman's first, when two share an ID).
pub fn cluster_by_id(id: u16) -> Option<&'static Cluster> {
    CLUSTERS.iter().find(|c| c.id == id)
}

pub fn cluster_by_name(name: &str) -> Option<&'static Cluster> {
    CLUSTERS.iter().find(|c| c.name == name)
}

/// Cluster name as herdsman reports it, falling back to the numeric id.
pub fn cluster_name(id: u16) -> String {
    cluster_by_id(id).map_or_else(|| id.to_string(), |c| c.name.clone())
}

/// Resolve a cluster given either by name or as a number.
pub fn resolve_cluster(name: &str) -> Option<u16> {
    cluster_by_name(name)
        .map(|c| c.id)
        .or_else(|| parse_number(name))
}

pub fn attribute_name(cluster: u16, attr: u16) -> String {
    attribute_name_for(cluster, attr, None)
}

/// herdsman `getClusterAttribute` by ID: the attribute of the frame's manufacturer, else the
/// standard one (manufacturer specific attributes need their manufacturer code).
pub fn attribute_name_for(cluster: u16, attr: u16, manufacturer_code: Option<u16>) -> String {
    find_table_attribute(cluster, attr, manufacturer_code)
        .map_or_else(|| attr.to_string(), |a| a.name.clone())
}

/// herdsman `getClusterAttribute` by ID in its table: the attribute of the frame's
/// manufacturer, else the standard one; `None` for one the table doesn't have.
fn find_table_attribute(
    cluster: u16,
    attr: u16,
    manufacturer_code: Option<u16>,
) -> Option<&'static Attribute> {
    let candidates = || {
        cluster_by_id(cluster)
            .into_iter()
            .flat_map(|c| c.attributes.iter().filter(move |a| a.id == attr))
    };
    candidates()
        .find(|a| manufacturer_code.is_some() && a.manufacturer_code == manufacturer_code)
        .or_else(|| candidates().find(|a| a.manufacturer_code.is_none()))
}

/// Resolve an attribute given either by name or as a number, with its data type if known.
/// Resolve an attribute given by name or number: `(id, data type if known, manufacturer code of a
/// manufacturer specific attribute)`.
pub fn resolve_attribute_mfr(cluster: u16, name: &str) -> Option<(u16, Option<u8>, Option<u16>)> {
    if let Some(a) =
        cluster_by_id(cluster).and_then(|c| c.attributes.iter().find(|a| a.name == name))
    {
        return Some((a.id, Some(a.data_type), a.manufacturer_code));
    }
    let id = parse_number(name)?;
    let data_type = cluster_by_id(cluster)
        .and_then(|c| {
            let standard = c
                .attributes
                .iter()
                .filter(|a| a.manufacturer_code.is_none());
            standard.clone().find(|a| a.id == id)
        })
        .map(|a| a.data_type);
    Some((id, data_type, None))
}

fn parse_number(s: &str) -> Option<u16> {
    match s.strip_prefix("0x") {
        Some(hex) => u16::from_str_radix(hex, 16).ok(),
        None => s.parse().ok(),
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn herdsman_clusters_resolve() {
        // clusters the hand written subset lacked
        for (id, name) in [
            (0x040d, "msCO2"),
            (0x0403, "msPressureMeasurement"),
            (0x0202, "hvacFanCtrl"),
            (0x0204, "hvacUserInterfaceCfg"),
            (0x0408, "msSoilMoisture"),
            (0xfcc0, "manuSpecificLumi"),
        ] {
            assert_eq!(cluster_name(id), name);
            assert_eq!(resolve_cluster(name), Some(id));
        }
        assert_eq!(attribute_name(0x0403, 0x0010), "scaledValue");
        assert_eq!(
            resolve_attribute_mfr(0x0202, "fanMode"),
            Some((0x0000, Some(dt::ENUM8), None))
        );
        // the first of attributes sharing an ID, as herdsman
        assert_eq!(attribute_name(0x0702, 786), "alternativeUnitOfMeasure");
        assert_eq!(cluster_name(0x7777), "30583");
    }

    /// herdsman's `attributeKeyValue` on its table: the type's non-value is `NaN` (`null`)
    /// unless it is the default, a special value or a bound; a value outside the restrictions
    /// is left out.
    #[test]
    fn incoming_attribute_values() {
        let c = Clusters::default();
        let value = |cluster, attr, v: Json| c.attribute_value(cluster, attr, None, v);
        // msTemperatureMeasurement.measuredValue (int16), msRelativeHumidity's (uint16)
        assert_eq!(
            value(0x0402, 0, json!(-32768)).unwrap(),
            ("measuredValue".into(), Json::Null)
        );
        assert_eq!(value(0x0402, 0, json!(2150)).unwrap().1, json!(2150));
        assert_eq!(value(0x0405, 0, json!(65535)).unwrap().1, Json::Null);
        // genPowerCfg.batteryPercentageRemaining: `max: 255`
        assert_eq!(value(0x0001, 0x0021, json!(255)).unwrap().1, json!(255));
        // msIlluminanceMeasurement.measuredValue: special 65535 (`Invalid`), default 0
        assert_eq!(value(0x0400, 0, json!(65535)).unwrap().1, json!(65535));
        assert_eq!(value(0x0400, 0, json!(0)).unwrap().1, json!(0));
        // genLevelCtrl.currentLevel: default 255
        assert_eq!(value(0x0008, 0, json!(255)).unwrap().1, json!(255));
        // hvacThermostat.localTemperatureCalibration: -25..25
        let (name, e) = value(0x0201, 0x0010, json!(-30)).unwrap_err();
        assert_eq!(name, "localTemperatureCalibration");
        assert_eq!(
            e.to_string(),
            "Status 'INVALID_VALUE' localTemperatureCalibration requires min of -25"
        );
        // an attribute neither knows keeps its ID and value
        assert_eq!(
            value(0x0402, 0x7777, json!(65535)).unwrap(),
            ("30583".into(), json!(65535))
        );
        let mut ignored = vec![];
        let data = c.named_data(
            0x0201,
            None,
            [(0x0000, json!(2150)), (0x0010, json!(-30))],
            |name, _| ignored.push(name.to_string()),
        );
        assert_eq!(Json::Object(data), json!({"localTemp": 2150}));
        assert_eq!(ignored, ["localTemperatureCalibration"]);
    }

    /// The typed table holds every cluster / attribute of the JSON in file order (the table was
    /// read from a parsed `Json` tree before).
    #[test]
    fn typed_table_matches_json() {
        let table: Json = serde_json::from_str(HERDSMAN_JSON).expect("table");
        let u16_at = |v: &Json| v.as_u64().and_then(|n| u16::try_from(n).ok());
        type Attr = (u16, String, u8, Option<u16>);
        let expected: Vec<(u16, String, Vec<Attr>)> = table["clusters"]
            .as_object()
            .expect("clusters")
            .iter()
            .filter_map(|(n, c)| {
                let attrs = c["attributes"].as_object()?.iter().filter_map(|(an, a)| {
                    Some((
                        u16_at(&a["ID"])?,
                        an.clone(),
                        u8::try_from(a["type"].as_u64()?).ok()?,
                        u16_at(&a["manufacturerCode"]),
                    ))
                });
                Some((u16_at(&c["ID"])?, n.clone(), attrs.collect()))
            })
            .collect();
        let actual: Vec<_> = CLUSTERS[..CLUSTERS.len() - 1]
            .iter()
            .map(|c| {
                let attrs = c
                    .attributes
                    .iter()
                    .map(|a| (a.id, a.name.clone(), a.data_type, a.manufacturer_code));
                (c.id, c.name.clone(), attrs.collect::<Vec<_>>())
            })
            .collect();
        assert!(expected.len() > 100);
        assert!(actual == expected, "cluster table differs");
        // each attribute carries what herdsman checks, read with the table
        let checked = |a: &Attribute| {
            a.rules
                .as_ref()
                .is_some_and(|r| (r.id, &r.name, r.data_type) == (a.id, &a.name, a.data_type))
        };
        let table = CLUSTERS[..CLUSTERS.len() - 1].iter();
        assert!(table.flat_map(|c| &c.attributes).all(checked));
    }

    /// An incoming value is checked against the attribute herdsman found by its ID and the
    /// frame's manufacturer code, not another one with the same name.
    #[test]
    fn incoming_value_checked_against_the_attribute_of_its_id() {
        let attribute = |id, max, manufacturer_code| CustomAttribute {
            max: Some(max),
            manufacturer_code: Some(manufacturer_code),
            ..CustomAttribute::new(id, "mode", dt::UINT8)
        };
        let custom = [
            CustomCluster {
                attributes: vec![attribute(0x0001, 10, 0x115f)],
                ..CustomCluster::new(0xfcc0, "manuSpecificA", &[], None)
            },
            CustomCluster {
                attributes: vec![attribute(0x0002, 100, 0x1234)],
                ..CustomCluster::new(0xfcc0, "manuSpecificB", &[], None)
            },
        ];
        let c = Clusters::new(&custom);
        assert_eq!(
            c.attribute_value(0xfcc0, 0x0002, Some(0x1234), json!(50))
                .unwrap(),
            ("mode".into(), json!(50))
        );
        let (_, e) = c
            .attribute_value(0xfcc0, 0x0001, Some(0x115f), json!(50))
            .unwrap_err();
        assert_eq!(
            e.to_string(),
            "Status 'INVALID_VALUE' mode requires max of 10"
        );
    }
}
