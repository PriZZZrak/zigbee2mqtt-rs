// The air quality monitors of herdsman's src/devices/heiman.ts (HS2AQ-EM, HS2AQ-EF-3.0): the
// custom cluster `heimanSpecificAirQuality` (src/lib/heiman.ts,
// `addCustomClusterHeimanSpecificAirQuality` and `..Short`), the local converters
// `heiman_hcho` / `heiman_air_quality` (and `fz.pm25`), and the genTime write of their configure. Scripts use
// them with `import "air_quality";`.

fn attribute(id, type) {
    if type == "int16" {
        #{ id: id, type: type, write: true, min: -32768 }
    } else if type == "uint8" {
        #{ id: id, type: type, write: true, max: 0xff }
    } else {
        #{ id: id, type: type, write: true, max: 0xffff }
    }
}

// herdsman's commands `setLanguage` (0x011b), `setUnitOfTemperature` (0x011c) and `getTime`
// (0x011d) are left out: a ZCL command ID is one byte, so they can't be sent (herdsman's
// `writeUInt8` would throw) and the custom cluster can't hold them.
fn custom_cluster() {
    custom_cluster("heimanSpecificAirQuality", 0xfc81, #{
        "language": attribute(0xf000, "uint8"),
        "unitOfMeasure": attribute(0xf001, "uint8"),
        // (0 is not charged, 1 is charging, 2 is fully charged)
        "batteryState": attribute(0xf002, "uint8"),
        "pm10measuredValue": attribute(0xf003, "uint16"),
        "tvocMeasuredValue": attribute(0xf004, "uint16"),
        "aqiMeasuredValue": attribute(0xf005, "uint16"),
        "temperatureMeasuredMax": attribute(0xf006, "int16"),
        "temperatureMeasuredMin": attribute(0xf007, "int16"),
        "humidityMeasuredMax": attribute(0xf008, "uint16"),
        "humidityMeasuredMin": attribute(0xf009, "uint16"),
        "alarmEnable": attribute(0xf00a, "uint16"),
    }, #{ manufacturer_code: 0x120b })
}

// `addCustomClusterHeimanSpecificAirQualityShort`: without a manufacturer code
fn custom_cluster_short() {
    custom_cluster("heimanSpecificAirQuality", 0xfc81, #{
        "batteryState": attribute(0xf002, "uint8"),
        "pm10measuredValue": attribute(0xf003, "uint16"),
        "aqiMeasuredValue": attribute(0xf005, "uint16"),
    }, #{})
}

// fz.pm25
fn fz_pm25() {
    #{
        cluster: "pm25Measurement",
        types: ["attributeReport", "readResponse"],
        convert: |msg, meta| {
            if "measuredValue" in msg.data {
                return #{ pm25: msg.data.measuredValue };
            }
        },
    }
}

// fzLocal.heiman_hcho
fn fz_hcho() {
    #{
        cluster: "msFormaldehyde",
        types: ["attributeReport", "readResponse"],
        convert: |msg, meta| {
            if msg.data.measuredValue != () {
                return #{ hcho: msg.data.measuredValue / 1000.0 };
            }
        },
    }
}

// fzLocal.heiman_air_quality
fn fz_air_quality() {
    #{
        cluster: "heimanSpecificAirQuality",
        types: ["attributeReport", "readResponse"],
        convert: |msg, meta| {
            let data = msg.data;
            let result = #{};
            if data.batteryState != () {
                result.battery_state = switch data.batteryState {
                    0 => "not_charging",
                    1 => "charging",
                    2 => "charged",
                    _ => (),
                };
            }
            if data.tvocMeasuredValue != () {
                result.voc = data.tvocMeasuredValue;
            }
            if data.aqiMeasuredValue != () {
                result.aqi = data.aqiMeasuredValue;
            }
            if data.pm10measuredValue != () {
                result.pm10 = data.pm10measuredValue;
            }
            result
        },
    }
}

// "Bug Heiman": the device doesn't ask for the time, so configure writes it, time-master +
// synchronised: UTC seconds since 2000 and the zone's offset, taken when the write is sent.
fn write_time() {
    zcl::computed(|meta| {
        let time = math_round((date_now() - 946684800000) / 1000.0);
        [zcl::write("genTime", [["timeStatus", 3], ["time", time], ["timeZone", timezone_offset() * -1 * 60]], #{ endpoint: 1 })]
    })
}
