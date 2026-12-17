//! Attribute values zigbee-herdsman gives converters as `NaN` (a type's non-value,
//! `processAttributePostRead`), `null` in the message: converters compute with `NaN` as
//! JavaScript does, not with `Number(null)`, 0.

use serde_json::json;

use super::*;

/// `fz.thermostat` on a TRVZB without a temperature reading: `localTemp` 0x8000 is `NaN`,
/// below -273.15 for `NaN >= -273.15`, so herdsman-converters publishes no `local_temperature`;
/// `precisionRound(NaN, 2) / 10` is `NaN`, published as `null`.
#[test]
fn thermostat_without_a_reading() {
    let reg = registry();
    let dev = device("TRVZB");
    let def = reg.find_device(&dev).expect("TRVZB");
    let report = msg(
        "hvacThermostat",
        "attributeReport",
        json!({"localTemp": null, "localTemperatureCalibration": null}),
    );
    assert_eq!(
        convert(&reg, &def, &dev, report),
        json!({"local_temperature_calibration": null})
    );
}

/// A script dividing the value (hobeian ZG-303Z-z: `msg.data.measuredValue / 100`) gets `NaN`,
/// as herdsman-converters does, and publishes `null`.
#[test]
fn script_computes_with_nan() {
    let reg = registry();
    let dev = device("ZG-303Z-z");
    let def = reg.find_device(&dev).expect("ZG-303Z-z");
    let report = msg(
        "msRelativeHumidity",
        "attributeReport",
        json!({"measuredValue": null}),
    );
    assert_eq!(convert(&reg, &def, &dev, report), json!({"humidity": null}));
}
