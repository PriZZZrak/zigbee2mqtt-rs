//! Custom clusters whose manufacturer code herdsman declares on the cluster only (not on each
//! attribute): requests still carry it (herdsman's `Endpoint` falls back to
//! `cluster.manufacturerCode`), and a manufacturer specific report still decodes to the
//! attribute (`getClusterAttribute` matches an attribute without a code of its own).

use super::*;

#[test]
fn cluster_manufacturer_code_reaches_requests_and_reports() {
    let reg = registry();
    // (model ID, manufacturer, cluster, its code, attribute ID, attribute name)
    let cases = [
        (
            "E2BP-UP",
            None::<&str>,
            0xfc09,
            4909,
            0x0000,
            "onOffClusterMode",
        ),
        (
            "E8331SRY800ZB",
            None,
            0xfc04,
            4190,
            0x0000,
            "indicatorLuminanceLevel",
        ),
        ("Mini1PM", Some("Shelly"), 0xfc01, 0x1490, 0x0001, "txCtl"),
        (
            "Ecowitt WS90",
            Some("Shelly"),
            0xfc01,
            0x1490,
            0x0000,
            "windSpeed",
        ),
        ("YNDX-00534", None, 0xfc03, 5130, 0x0001, "switchMode"),
        (
            "3RPL01084Z",
            None,
            0x042e,
            5127,
            0x0000,
            "totalVolatileOrganicCompounds",
        ),
        ("SP2600ZB", None, 0xff01, 4508, 0x0002, "keypadLockout"),
    ];
    for (model_id, manufacturer, cluster, code, attribute, name) in cases {
        let dev = DeviceRecord {
            manuf_name: manufacturer.map(Into::into),
            ..device(model_id)
        };
        let def = reg.find_device(&dev).expect(model_id);
        let clusters = def.clusters();
        assert_eq!(
            clusters.request_manufacturer(cluster, None),
            Some(code),
            "{model_id}: requests to {cluster:#06x}"
        );
        assert_eq!(
            clusters
                .find_attribute_name(cluster, attribute, Some(code))
                .as_deref(),
            Some(name),
            "{model_id}: report of {attribute:#06x}"
        );
    }
}
