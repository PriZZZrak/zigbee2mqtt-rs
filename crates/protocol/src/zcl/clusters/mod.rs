//! Cluster and attribute resolution for one device ([`Clusters`]): its custom clusters
//! ([`custom`]) over zigbee-herdsman's table ([`table`]).

use std::borrow::Cow;

use serde_json::{Map, Value as Json};

use super::restrictions::AttributeRules;

mod custom;
mod table;

pub use custom::{CustomAttribute, CustomCluster};
use table::{Attribute, cluster_by_id, find_table_attribute, resolve_attribute_mfr};
pub use table::{
    HERDSMAN, HerdsmanClusterRaw, attribute_name, cluster_name, herdsman_cluster_raw,
    resolve_cluster,
};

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

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::zcl::dt;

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
