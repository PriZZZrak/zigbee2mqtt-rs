// HOBEIAN ZG-204ZL-z — Luminance motion sensor (pvvx/ZigbeeTLc)
// Port of the zigbee-herdsman-converters definition (src/devices/zigbeetlc.ts, "ZG-204ZL-z").

device(#{
    zigbee_model: ["ZG-204ZL-z"],
    model: "ZG-204ZL-z",
    vendor: "HOBEIAN",
    description: "Luminance motion sensor (pvvx/ZigbeeTLc)",
    ota: true,

    extend: [
        battery(#{ voltage: true }),
        illuminance(),
        occupancy(),
        on_off(#{ power_on_behavior: false, description: "Enable remote On/Off binding. ON: occupancy occupied sends action \"on\", clear sends action \"off\". OFF: no occupancy actions." }),
        enum_lookup(#{ name: "power_on_behavior", cluster: "genOnOff", attribute: "startUpOnOff", lookup: [["off", 0], ["on", 1], ["toggle", 2], ["previous", 255]], description: "Power-on behavior for state (remote On/Off enable)" }),
        numeric(#{ name: "pir_timeout", cluster: "msOccupancySensing", attribute: "pirOToUDelay", unit: "s", value_min: 0, value_max: 65535, access: "ALL", entity_category: "config", description: "Occupancy hold time, 0 disables motion detection" }),
        enum_lookup(#{ name: "light_level", cluster: "msIlluminanceLevelSensing", attribute: "levelStatus", lookup: [["on_target", 0], ["below_target", 1], ["above_target", 2], ["unknown", 255]], access: "STATE_GET", reporting: #{ min: "MIN", max: "1_HOUR", change: 1 }, description: "Illuminance relative to the illuminance threshold" }),
        numeric(#{ name: "illuminance_threshold", cluster: "msIlluminanceLevelSensing", attribute: #{ id: 20483, type: 34 }, unit: "lx", value_min: 0, value_max: 3576000, access: "ALL", entity_category: "config", description: "On motion, \"on\" is only sent if the illuminance is not above this, 0 disables the check" }),
        numeric(#{ name: "illuminance_measurement_interval", cluster: "msIlluminanceLevelSensing", attribute: #{ id: 20480, type: 32 }, unit: "s", value_min: 3, value_max: 60, access: "ALL", entity_category: "config", description: "Illuminance measurement interval" }),
        numeric(#{ name: "illuminance_offset", cluster: "msIlluminanceLevelSensing", attribute: #{ id: 20481, type: 33 }, value_min: 0, value_max: 65535, access: "ALL", entity_category: "config", description: "Illuminance sensor zero calibration in raw ADC units" }),
        numeric(#{ name: "illuminance_maximum", cluster: "msIlluminanceLevelSensing", attribute: #{ id: 20482, type: 33 }, unit: "lx", value_min: 0, value_max: 65535, access: "ALL", entity_category: "config", description: "Reported illuminance at full scale" }),
        commands_on_off(),
    ],
});
