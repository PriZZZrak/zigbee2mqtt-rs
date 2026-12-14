// Tuya TS0601_cover_4 — Cover
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "TS0601_cover_4").

// `meta.device.meta.openingMode`, or datapoint 101 earlier in the same message (herdsman sets
// the meta while converting it)
fn opening_mode(meta, dp) {
    let mode = meta.device.meta.openingMode;
    for entry in meta.msg?.data?.dpValues ?? [] {
        if entry.dp == dp { break; }
        if entry.dp == 101 { mode = if tuya::dp_value(entry) == 0 { "tilt" } else { "lift" }; }
    }
    mode
}

// `am43Position(converter)`: the position is the tilt in tilt mode
fn am43_position(dp, scale) {
    #{ from: |v, meta| {
        let value = scale.call(v, meta);
        let result = #{ state: if value == 0 { "CLOSE" } else { "OPEN" } };
        result[if opening_mode(meta, dp) == "tilt" { "tilt" } else { "position" }] = value;
        result
    } }
}

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_zah67ekd" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_icka1clh" },
    ],
    model: "TS0601_cover_4",
    vendor: "Tuya",
    description: "Cover",
    white_label: [
        #{ vendor: "Moes", model: "AM43-0.45/40-ES-EB", description: "Roller blind/shades drive motor", fingerprint: [#{ manufacturer_name: "_TZE200_zah67ekd" }, #{ manufacturer_name: "_TZE200_icka1clh" }] },
    ],

    exposes: |device, options| [
        if !(device.is_dummy_device ?? false) && device.meta?.openingMode == "tilt" {
            e::cover_tilt().set_access("tilt", access::STATE_SET)
        } else {
            e::cover().with_position().set_access("position", access::STATE_SET)
        },
        e::enum_("motor_direction", access::STATE_SET, ["normal", "reversed"]).with_description("Motor rotation direction").with_category("config"),
        e::numeric("motor_speed", access::STATE_SET).with_unit("rpm").with_description("Motor speed").with_value_min(0).with_value_max(255),
        e::enum_("opening_mode", access::STATE_SET, ["tilt", "lift"]).with_description("Opening mode"),
        e::enum_("set_upper_limit", access::SET, ["SET"]).with_description("Set the upper limit, to reset limits use factory_reset"),
        e::enum_("set_bottom_limit", access::SET, ["SET"]).with_description("Set the bottom limit, to reset limits use factory_reset"),
        e::binary("factory_reset", access::SET, true, false).with_description("Factory reset the device"),
    ],

    extend: [
        tuya::base(),
        tuya::datapoints([
            [1, (), ()], // last control command, not the actual state, which is derived from the position instead
            [1, "state", "coverAction"],
            [2, (), am43_position(2, |v, meta| if meta.options.invert_cover ?? false { 100 - v } else { v })],
            [3, (), am43_position(3, |v, meta| v)],
            [2, "position", "coverPosition"],
            [2, "tilt", "coverPosition"],
            [5, "motor_direction", "tubularMotorDirection"],
            [7, (), ()], // work_state, not useful, ignore
            [101, (), #{ from: |v, meta| {
                let mode = if v == 0 { "tilt" } else if v == 1 { "lift" } else { () };
                let result = #{ opening_mode: mode };
                if meta.device.meta.openingMode != mode {
                    // Keep the current position when switching between position and tilt
                    let from = if mode == "tilt" { "position" } else { "tilt" };
                    let to = if mode == "tilt" { "tilt" } else { "position" };
                    if meta.state[from] != () { result[to] = meta.state[from]; }
                }
                result
            } }],
            [101, "opening_mode", #{ lookup: #{ "tilt": tuya::enum_(0), "lift": tuya::enum_(1) } }],
            [102, "factory_reset", "raw"],
            [103, "set_upper_limit", "setLimit"],
            [104, "set_bottom_limit", "setLimit"],
            [105, "motor_speed", "raw"],
        ]),
        // `meta.device.meta.openingMode = mode; meta.device.save(); meta.deviceExposesChanged()`
        extend(#{ responders: [#{ cluster: "manuSpecificTuya",
            types: ["commandDataReport", "commandDataResponse", "commandActiveStatusReport"],
            respond: |msg, meta| {
                let actions = [];
                let mode = meta.device.meta.openingMode;
                for entry in msg.data.dpValues ?? [] {
                    if entry.dp != 101 { continue; }
                    let v = tuya::dp_value(entry);
                    let new_mode = if v == 0 { "tilt" } else if v == 1 { "lift" } else { () };
                    if new_mode != mode {
                        mode = new_mode;
                        actions += [zcl::set_device_meta("openingMode", mode), zcl::exposes_changed()];
                    }
                }
                actions
            } }] }),
    ],

    configure: [
        zcl::set_power_source("Mains (single phase)"),
    ],
});
