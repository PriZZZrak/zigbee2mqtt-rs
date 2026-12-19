// BlitzWolf BW-IS3 — Rechargeable Zigbee PIR motion sensor
// Port of the zigbee-herdsman-converters definition (src/devices/blitzwolf.ts, "BW-IS3").
// legacy.fz.blitzwolf_occupancy_with_timeout in Rhai: the first datapoint of a commandDataResponse
// as `occupancy: 1` (datapoint 3) or 0 through fz.occupancy_with_timeout, whose timers run in the
// responder.

// `{...msg, type: "attributeReport", data: {occupancy: dpValue.dp === dataPoints.occupancy ? 1 : 0}}`
fn occupancy_message(msg) {
    #{ type: "attributeReport", data: #{ occupancy: if msg.data.dpValues[0].dp == 3 { 1 } else { 0 } } }
}

device(#{
    zigbee_model: ["5j6ifxj", "5j6ifxj\u0000"],
    model: "BW-IS3",
    vendor: "BlitzWolf",
    description: "Rechargeable Zigbee PIR motion sensor",

    exposes: [
        e::occupancy(),
    ],

    from_zigbee: [
        extend(#{
            from_zigbee: [#{ cluster: "manuSpecificTuya", types: ["commandDataResponse"],
                convert: |msg, meta| fz::occupancy_with_timeout().convert(occupancy_message(msg), meta) }],
            responders: [#{ cluster: "manuSpecificTuya", types: ["commandDataResponse"],
                respond: |msg, meta| fz::occupancy_with_timeout().respond(occupancy_message(msg), meta) }],
        }),
    ],
});
