// Sygonix SY-6872860 — Tubular motor
// Port of the zigbee-herdsman-converters definition (src/devices/sygonix.ts).
// The favorite position the motor reports (DP 19) is kept in the store; goto_favorite sends it
// as the position (DP 2). A request changing it (or the limits, or the direction), a query of
// the position, a restart and an announce forget it.

fn favorite_key() { "sygonix_favorite_position" }

fn datapoints() {
    tuya::datapoints([
        [1, "motor_state", #{ from: |v, meta| {
            let v = if meta.options.invert_cover == true { 2 - v } else { v };
            get_from_lookup(v, #{ "0": "opening", "1": "stopped", "2": "closing" })
        } }],
        [1, "state", #{ to: |v, meta| {
            let v = if meta.options.invert_cover == true {
                get_from_lookup(v, [["OPEN", "CLOSE"], ["CLOSE", "OPEN"], ["STOP", "STOP"], ["CONTINUE", "CONTINUE"]])
            } else {
                v
            };
            tuya::enum_(get_from_lookup(v, [["OPEN", 0], ["STOP", 1], ["CLOSE", 2], ["CONTINUE", 3]]))
        } }, #{ optimistic: false }],
        // DP2 = set, DP3 = report
        [2, "position", #{ to: "coverPosition" }, #{ optimistic: false }],
        [2, "goto_favorite", #{ to: |v, meta| {
            if v != "recall" {
                throw "goto_favorite must be 'recall'";
            }
            let position = store_get(meta, favorite_key());
            if position == () {
                throw "Favorite position has not been reported; query the current position first";
            }
            if !is_integer(position) || position < 1 || position > 100 {
                throw "Favorite position is unset or invalid; the motor must report an integer from 1 to 100";
            }
            position
        } }, #{ optimistic: false }],
        [3, (), #{ from: |v, meta| {
            let position = if meta.options.invert_cover == true { 100 - v } else { v };
            #{ position: position, state: if position == 0 { "CLOSE" } else { "OPEN" } }
        } }],
        [5, "motor_direction", "tubularMotorDirection"],
        [10, "travel_time", "raw"],
        [13, "battery", "raw"],
        [16, "cover_limit", #{ lookup: #{ up: tuya::enum_(0), down: tuya::enum_(1) } }],
        [19, "favorite_position", #{
            // Recall only confirmed native values, never retained or optimistic MQTT state.
            from: |v, meta| {
                store_put(meta, favorite_key(), v);
                v
            },
            to: "raw",
        }, #{ optimistic: false }],
    ])
}

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_hva0ao7p" },
    ],
    model: "SY-6872860",
    vendor: "Sygonix",
    description: "Tubular motor",

    options: [
        e::binary("invert_cover", access::SET, true, false).with_description("Inverts the reported cover position and the state derived from it, false: open=100,close=0, true: open=0,close=100 (default false)."),
    ],

    // `{...tuya.tz.datapoints, convertSet, convertGet}`: before the datapoints
    to_zigbee: [#{
        key: ["motor_state", "state", "position", "goto_favorite", "motor_direction", "travel_time",
              "battery", "cover_limit", "favorite_position"],
        convert_set: |key, value, meta| {
            if ["favorite_position", "cover_limit", "motor_direction"].some(|p| p in meta.message) {
                store_clear(meta, favorite_key());
            }
            datapoints().convert_set(key, value, meta)
        },
        convert_get: |key, meta| {
            if key != "position" {
                throw `Getting '${key}' is not supported`;
            }
            store_clear(meta, favorite_key());
            zcl::command("manuSpecificTuya", "dataQuery", #{})
        },
    }],

    // herdsman's `stop` clears the store too: it isn't kept across restarts here
    on_event: [#{ events: ["start", "deviceAnnounce"], actions: |event, meta| {
        store_clear(meta, favorite_key());
        if event == "start" {
            zcl::optional(zcl::command("manuSpecificTuya", "dataQuery", #{}))
        }
    } }],

    exposes: [
        e::cover_position(),
        e::battery(),
        e::enum_("motor_state", access::STATE, ["opening", "closing", "stopped"]).with_description("Current motor movement status").with_category("diagnostic"),
        e::enum_("motor_direction", access::STATE_SET, ["normal", "reversed"]).with_description("Motor rotation direction. Changing direction clears the limit positions and preferred position").with_category("config"),
        e::enum_("cover_limit", access::SET, ["up", "down"]).with_description("Move to the desired position, stop, then save it as the upper or lower limit").with_category("config"),
        e::numeric("favorite_position", access::STATE_SET).with_unit("%").with_value_min(0).with_value_max(100).with_value_step(1).with_description("Preferred position in the motor's native scale (not affected by invert_cover); 0 means unset").with_category("config"),
        e::enum_("goto_favorite", access::SET, ["recall"]).with_label("Go to favorite").with_description("Move to the preferred position reported by the motor"),
        e::numeric("travel_time", access::STATE).with_unit("ms").with_description("Calibrated travel time").with_category("diagnostic"),
    ],

    extend: [
        tuya::base(#{ query_on_configure: true, query_on_device_announce: true }),
        without_to_zigbee(datapoints()),
    ],
});
