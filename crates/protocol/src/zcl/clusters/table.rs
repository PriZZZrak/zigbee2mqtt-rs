//! zigbee-herdsman's cluster table (`Zcl.Clusters`): typed for name resolution and the checks
//! of attribute values, and as the table writes it for `bridge/definitions`.

use std::sync::LazyLock;

use indexmap::IndexMap;
use serde_json::value::RawValue;

use super::super::dt;
use super::super::restrictions::AttributeRules;

pub struct Attribute {
    pub id: u16,
    /// borrowed from the embedded table, as the cluster's name
    pub name: &'static str,
    pub data_type: u8,
    /// Manufacturer specific attribute of a standard cluster
    pub manufacturer_code: Option<u16>,
    /// What herdsman checks of it, read once from the table (`None` for `manuSpecificLumi`'s,
    /// which herdsman's table doesn't have)
    pub(super) rules: Option<AttributeRules>,
}

pub struct Cluster {
    pub id: u16,
    pub name: &'static str,
    pub attributes: Vec<Attribute>,
}

/// zigbee-herdsman's `Zcl.Clusters` and herdsman-converters' `ACTIONS` names (generated from
/// zigbee-herdsman 11.3.0 / zigbee-herdsman-converters 26.139.0): the table zigbee2mqtt publishes as
/// `bridge/definitions`.
static HERDSMAN_JSON: &str = include_str!("../herdsman_clusters.json");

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
    #[serde(borrow)]
    attributes: Option<IndexMap<&'static str, RawAttribute>>,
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

fn parse_cluster(name: &'static str, c: RawCluster) -> Option<Cluster> {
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
    let raw: IndexMap<&'static str, RawCluster> =
        serde_json::from_str(HERDSMAN.clusters.get()).expect("herdsman_clusters.json clusters");
    let mut clusters: Vec<Cluster> = raw
        .into_iter()
        .filter_map(|(n, c)| parse_cluster(n, c))
        .collect();
    clusters.push(Cluster {
        id: 0xfcc0,
        name: "manuSpecificLumi",
        attributes: vec![Attribute {
            id: 0x0009,
            name: "mode",
            data_type: dt::UINT8,
            manufacturer_code: None,
            rules: None,
        }],
    });
    clusters
});

/// The cluster with `id` (herdsman's first, when two share an ID).
pub fn cluster_by_id(id: u16) -> Option<&'static Cluster> {
    CLUSTERS.iter().find(|c| c.id == id)
}

pub fn cluster_by_name(name: &str) -> Option<&'static Cluster> {
    CLUSTERS.iter().find(|c| c.name == name)
}

/// Cluster name as herdsman reports it, falling back to the numeric id.
pub fn cluster_name(id: u16) -> String {
    cluster_by_id(id).map_or_else(|| id.to_string(), |c| c.name.to_string())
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
        .map_or_else(|| attr.to_string(), |a| a.name.to_string())
}

/// herdsman `getClusterAttribute` by ID in its table: the attribute of the frame's
/// manufacturer, else the standard one; `None` for one the table doesn't have.
pub(super) fn find_table_attribute(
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
    use serde_json::Value as Json;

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
                    .map(|a| (a.id, a.name.to_string(), a.data_type, a.manufacturer_code));
                (c.id, c.name.to_string(), attrs.collect::<Vec<_>>())
            })
            .collect();
        assert!(expected.len() > 100);
        assert!(actual == expected, "cluster table differs");
        // each attribute carries what herdsman checks, read with the table
        let checked = |a: &Attribute| {
            a.rules
                .as_ref()
                .is_some_and(|r| (r.id, &*r.name, r.data_type) == (a.id, a.name, a.data_type))
        };
        let table = CLUSTERS[..CLUSTERS.len() - 1].iter();
        assert!(table.flat_map(|c| &c.attributes).all(checked));
    }
}
