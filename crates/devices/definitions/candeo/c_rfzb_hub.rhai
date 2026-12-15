// Candeo C-RFZB-HUB — Kinetic RF to Zigbee gateway
// Port of the zigbee-herdsman-converters definition (src/devices/candeo.ts, "C-RFZB-HUB").
//
// `kinetic_rf_button_multi_press` counts the presses of a button (an endpoint) and publishes
// `button_<n>_<count>_pressed` `timeout` ms after the last one, when the count is one of the
// enabled `actions`. herdsman's timer reads the count when it fires and resets it; here each
// press replaces the timer with one carrying the count so far, and a press after the last
// timer's time starts a new count.

const ACTIONS = ["single", "double", "triple", "quadruple", "quintuple"];

fn action_list() {
    let list = [];
    for button in 1..=10 {
        for state in global::ACTIONS {
            list.push(`button_${button}_${state}_pressed`);
        }
    }
    list
}

device(#{
    fingerprint: [#{ model_id: "C-RFZB-HUB", manufacturer_name: "Candeo" }],
    model: "C-RFZB-HUB",
    vendor: "Candeo",
    description: "Kinetic RF to Zigbee gateway",

    exposes: [e::action(action_list())],

    from_zigbee: [#{
        cluster: "genOnOff",
        types: ["attributeReport", "readResponse"],
        options: [
            e::enum_("actions", access::SET, [
                "single",
                "single & double",
                "single, double & triple",
                "single, double, triple & quadruple",
                "single, double, triple, quadruple & quintuple",
            ]).with_description("Which press actions do you wish to detect (default: single)?"),
            e::numeric("timeout", access::SET).with_value_min(500).with_value_max(1500).with_unit("ms").with_description("Time in ms to delay sending of action since last event to allow for multi-press event detection (ignored if only single event is being detected)."),
        ],
        convert: |msg, meta| {
            if already_processed(msg, meta) {
                return;
            }
            if msg.data.onOff == () {
                return;
            }
            let endpoint = msg.endpoint;
            let actions = meta.options.actions;
            if type_of(actions) != "string" || actions == "" || actions == "single" {
                return #{ action: `button_${endpoint}_single_pressed` };
            }
            let timeout = if is_number(meta.options.timeout) { meta.options.timeout } else { 1000 };
            let now = date_now();
            let count = if now < store_get(meta, "deadline_" + endpoint, 0) {
                store_get(meta, "button_click_count_" + endpoint, 0) + 1
            } else {
                1
            };
            store_put(meta, "button_click_count_" + endpoint, count);
            store_put(meta, "deadline_" + endpoint, now + timeout);
            // handed to the responder below, which replaces the timer
            store_put(meta, "pending_" + endpoint, #{ count: count, timeout: timeout, actions: actions });
        },
    }],

    responders: [#{
        cluster: "genOnOff",
        types: ["attributeReport", "readResponse"],
        respond: |msg, meta| {
            let endpoint = msg.endpoint;
            let pending = store_get(meta, "pending_" + endpoint);
            if pending == () {
                return [];
            }
            store_clear(meta, "pending_" + endpoint);
            let key = "button_" + endpoint;
            let steps = [zcl::cancel_timers(key)];
            // `actions.split(/[, &]+/)`
            let separated = pending.actions;
            separated.replace(",", " ");
            separated.replace("&", " ");
            let enabled = separated.split(" ").filter(|a| a != "");
            if pending.count <= ACTIONS.len() {
                let action = ACTIONS[pending.count - 1];
                if action in enabled {
                    steps.push(zcl::timer(key, pending.timeout.to_int(), zcl::publish_state(#{ action: `button_${endpoint}_${action}_pressed` })));
                }
            }
            steps
        },
    }],
});
