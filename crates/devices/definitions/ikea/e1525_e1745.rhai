// IKEA E1525/E1745 — TRADFRI motion sensor
// Port of the zigbee-herdsman-converters definition (src/devices/ikea.ts, "E1525/E1745").

// Whether a motion counts: in night mode (`ctrlbits` bit 0: bright light detected) only with the
// option off, or while the occupancy timer runs
fn detected(msg, meta) {
    if (msg.data.ctrlbits & 1) == 0 { return true; }
    let check = meta.options.illuminance_below_threshold_check;
    (check != () && !js_truthy(check)) || store_get(meta, "occupied_until_" + msg.endpoint, 0.0) > date_now()
}

// tradfriOccupancy()
fn tradfri_occupancy() {
    extend(#{
        exposes: [
            e::binary("occupancy", access::STATE, true, false).with_description("Indicates whether the device detected occupancy"),
            e::binary("illuminance_above_threshold", access::STATE, true, false)
                .with_description("Indicates whether the device detected bright light (works only in night mode)")
                .with_category("diagnostic"),
        ],
        from_zigbee: [#{
            cluster: "genOnOff", types: ["commandOnWithTimedOff"],
            options: [e::occupancy_timeout(), e::illuminance_below_threshold_check()],
            convert: |msg, meta| {
                if !detected(msg, meta) { return (); }
                #{ occupancy: true, illuminance_above_threshold: (msg.data.ctrlbits & 1) != 0 }
            },
        }],
        responders: [#{
            cluster: "genOnOff", types: ["commandOnWithTimedOff"],
            respond: |msg, meta| {
                if !detected(msg, meta) { return []; }
                let option = meta.options.occupancy_timeout;
                let ms = 1000 * if option == () { msg.data.ontime / 10.0 } else { js_number(option) };
                let timer = "occupancy_" + msg.endpoint;
                let until_key = "occupied_until_" + msg.endpoint;
                if ms == 0.0 {
                    store_clear(meta, until_key);
                    return [zcl::cancel_timers(timer)];
                }
                store_put(meta, until_key, date_now() + ms);
                [zcl::cancel_timers(timer), zcl::timer(timer, ms.to_int(), zcl::publish_state(#{ occupancy: false }))]
            },
        }],
    })
}

// tradfriRequestedBrightness(): 76 (30 %) or 254 (100 %)
fn tradfri_requested_brightness() {
    extend(#{
        exposes: [
            e::numeric("requested_brightness_level", access::STATE).with_value_min(76).with_value_max(254).with_category("diagnostic"),
            e::numeric("requested_brightness_percent", access::STATE).with_value_min(30).with_value_max(100).with_category("diagnostic"),
        ],
        from_zigbee: [#{
            cluster: "genLevelCtrl", types: ["commandMoveToLevelWithOnOff"],
            convert: |msg, meta| #{
                requested_brightness_level: msg.data.level,
                requested_brightness_percent: map_number_range(msg.data.level, 0, 254, 0, 100),
            },
        }],
    })
}

device(#{
    zigbee_model: ["TRADFRI motion sensor"],
    model: "E1525/E1745",
    vendor: "IKEA",
    description: "TRADFRI motion sensor",
    ota: true,

    extend: [
        custom_cluster("manuSpecificIkeaUnknown", 64636, #{  }, #{ manufacturer_code: 4476 }),
        tradfri_occupancy(),
        tradfri_requested_brightness(),
        identify(#{ is_sleepy: true }),
        ikea::battery(),
    ],
});
