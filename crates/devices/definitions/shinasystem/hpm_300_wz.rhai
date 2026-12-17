// ShinaSystem HPM-300-WZ — SiHAS mmWave presence sensor
// Port of the zigbee-herdsman-converters definition (src/devices/shinasystem.ts, "HPM-300-WZ").

device(#{
    zigbee_model: ["HPM-300-WZ"],
    model: "HPM-300-WZ",
    vendor: "ShinaSystem",
    description: "SiHAS mmWave presence sensor",

    extend: [
        custom_cluster("msOccupancySensing", 1030, #{ "presenceStatus": #{ id: 36864, type: 33, max: 65535 }, "movementSensitivity": #{ id: 36865, type: 33, write: true, max: 65535 }, "leavingHoldTime": #{ id: 36866, type: 33, write: true, max: 60000 }, "occupancySensitivity": #{ id: 36867, type: 33, write: true, max: 65535 }, "ledBrightness": #{ id: 36868, type: 32, write: true, max: 100 }, "entrySensitivity": #{ id: 36869, type: 33, write: true, max: 65535 }, "lastMovementValue": #{ id: 36870, type: 33, max: 65535 }, "lastOccupancyValue": #{ id: 36871, type: 33, max: 65535 }, "peakMovementValue": #{ id: 36872, type: 33, max: 65535 }, "peakOccupancyValue": #{ id: 36873, type: 33, max: 65535 }, "peakClear": #{ id: 36874, type: 33, write: true, max: 65535 }, "movementHoldTime": #{ id: 36875, type: 33, write: true, min: 5, max: 60000 }, "occupancyHoldTime": #{ id: 36876, type: 33, write: true, min: 5, max: 60000 } }),
        occupancy(),
        enum_lookup(#{ name: "presence_status", lookup: [["inactive", 0], ["leaving", 1], ["occupied", 2], ["moving", 3], ["offline", 9]], cluster: "msOccupancySensing", attribute: "presenceStatus", description: "Current presence status", access: "STATE_GET", reporting: #{ min: 1, max: "1_HOUR", change: 0 } }),
        numeric(#{ name: "movement_hold_time", cluster: "msOccupancySensing", attribute: "movementHoldTime", description: "Duration for which the moving state is maintained", value_min: 5, value_max: 60000, unit: "s", entity_category: "config" }),
        numeric(#{ name: "occupancy_hold_time", cluster: "msOccupancySensing", attribute: "occupancyHoldTime", description: "Duration for which the occupied state is maintained", value_min: 5, value_max: 60000, unit: "s", entity_category: "config" }),
        numeric(#{ name: "leaving_hold_time", cluster: "msOccupancySensing", attribute: "leavingHoldTime", description: "Duration for which the leaving state is maintained", value_min: 5, value_max: 60000, unit: "s", entity_category: "config" }),
        numeric(#{ name: "entry_sensitivity", cluster: "msOccupancySensing", attribute: "entrySensitivity", description: "Sensitivity of the initial detection while inactive (lower is more sensitive)", value_min: 15, value_max: 6000, entity_category: "config" }),
        numeric(#{ name: "movement_sensitivity", cluster: "msOccupancySensing", attribute: "movementSensitivity", description: "Movement detection sensitivity (lower is more sensitive)", value_min: 10, value_max: 6000, entity_category: "config" }),
        numeric(#{ name: "occupancy_sensitivity", cluster: "msOccupancySensing", attribute: "occupancySensitivity", description: "Occupancy detection sensitivity (lower is more sensitive)", value_min: 10, value_max: 6000, entity_category: "config" }),
        numeric(#{ name: "led_brightness", cluster: "msOccupancySensing", attribute: "ledBrightness", description: "Status LED brightness", value_min: 0, value_max: 100, unit: "%", entity_category: "config" }),
        numeric(#{ name: "last_movement_value", cluster: "msOccupancySensing", attribute: "lastMovementValue", description: "Last measured movement value", access: "STATE_GET", reporting: #{ min: 120, max: 7200, change: 0 }, entity_category: "diagnostic" }),
        numeric(#{ name: "last_occupancy_value", cluster: "msOccupancySensing", attribute: "lastOccupancyValue", description: "Last measured occupancy value", access: "STATE_GET", reporting: #{ min: 120, max: 7200, change: 0 }, entity_category: "diagnostic" }),
        numeric(#{ name: "peak_movement_value", cluster: "msOccupancySensing", attribute: "peakMovementValue", description: "Peak measured movement value", access: "STATE_GET", reporting: #{ min: 10, max: 7200, change: 0 }, entity_category: "diagnostic" }),
        numeric(#{ name: "peak_occupancy_value", cluster: "msOccupancySensing", attribute: "peakOccupancyValue", description: "Peak measured occupancy value", access: "STATE_GET", reporting: #{ min: 10, max: 7200, change: 0 }, entity_category: "diagnostic" }),
        enum_lookup(#{ name: "peak_clear", lookup: [["clear", 0]], cluster: "msOccupancySensing", attribute: "peakClear", description: "Reset the peak movement and occupancy values", access: "SET", entity_category: "config" }),
    ],
});
