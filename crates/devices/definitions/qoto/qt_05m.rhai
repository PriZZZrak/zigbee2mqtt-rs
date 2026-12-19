// QOTO QT-05M — Solar powered garden watering timer
// Port of the zigbee-herdsman-converters definition (src/devices/qoto.ts, "QT-05M").
// legacy.fz.watering_timer, legacy.tz.valve_state / shutdown_timer / valve_state_auto_shutdown in Rhai.

// dataPoints.wateringTimer
fn watering_dp(key) {
    switch key {
        "valve_state_auto_shutdown" => 2,
        "water_flow" => 3,
        "shutdown_timer" => 11,
        "remaining_watering_time" => 101,
        "valve_state" => 102,
        "last_watering_duration" => 107,
        "battery" => 110,
    }
}

// `sendDataPointValue(entity, dataPoints.wateringTimer[key], value)` (publishes no state)
fn tz_watering(key) {
    #{ key: [key], convert_set: |key, value, meta| tuya::send_dp(watering_dp(key), tuya::DP_VALUE, value, #{ legacy: true }) }
}

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_arge1ptm" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_anv5ujhv" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_xlppj4f5" },
    ],
    model: "QT-05M",
    vendor: "QOTO",
    description: "Solar powered garden watering timer",

    exposes: [
        e::numeric("water_flow", access::STATE).with_unit("%").with_description("Current water flow in %.").with_value_min(0),
        e::numeric("last_watering_duration", access::STATE).with_unit("sec").with_description("Last watering duration in seconds.").with_value_min(0),
        e::numeric("remaining_watering_time", access::STATE).with_unit("sec").with_description("Remaining watering time (for auto shutdown). Updates every minute, and every 10s in the last minute.").with_value_min(0),
        e::numeric("valve_state", access::STATE_SET).with_unit("%").with_description("Set valve to %.").with_value_min(0).with_value_max(100).with_value_step(5),
        e::numeric("valve_state_auto_shutdown", access::STATE_SET).with_unit("%").with_description("Set valve to % with auto shutdown. Must be set before setting the shutdown timer.").with_value_min(0).with_value_max(100).with_value_step(5),
        e::numeric("shutdown_timer", access::STATE_SET).with_unit("sec").with_description("Auto shutdown in seconds. Must be set after setting valve state auto shutdown.").with_value_min(0).with_value_max(14400),
        e::battery(),
    ],

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataReport"],
           convert: |msg, meta| {
               let result = #{};
               for dp_value in msg.data.dpValues {
                   let value = tuya::dp_value(dp_value);
                   switch dp_value.dp {
                       3 => result.water_flow = value,
                       101 => result.remaining_watering_time = value,
                       107 => result.last_watering_duration = value,
                       102 => result.valve_state = value,
                       11 => result.shutdown_timer = value,
                       2 => { result.valve_state_auto_shutdown = value; result.valve_state = value; }
                       110 => result.battery = value,
                   }
               }
               result
           } },
    ],
    to_zigbee: [
        tz_watering("valve_state"),
        tz_watering("shutdown_timer"),
        tz_watering("valve_state_auto_shutdown"),
    ],
});
