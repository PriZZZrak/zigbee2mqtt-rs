// LibraSoft visspoint-io4 — I/O module with 4 relays and 4 dry contact inputs
// Port of the zigbee-herdsman-converters definition (src/devices/librasoft.ts, "visspoint-io4").

// getTrigger: the pulse time of a channel, kept in the device meta ("visspointTrigger", e.g.
// #{ "1": 0.5 }); the published state is the fallback for values stored before
fn trigger_of(device, state, endpoint_name) {
    let stored = if type_of(device.meta) == "map" && type_of(device.meta.visspointTrigger) == "map" {
        device.meta.visspointTrigger[endpoint_name]
    };
    js_number(if stored != () { stored } else {
        let published = state["trigger_" + endpoint_name];
        if published != () { published } else { 0 }
    })
}

// parseTrigger: 0 switches pulses off; anything between 0 and 0.1 s would round to 0 and turn a
// pulse into a permanent ON
fn parse_trigger(value) {
    let seconds = if is_number(value) { js_number(value) } else if type_of(value) == "string" {
        let text = value;
        text.trim();
        if text != "" { js_number(value) } else { js_number("x") }
    } else { js_number("x") };
    if !seconds.is_finite() || (seconds != 0 && (seconds < 0.1 || seconds > 6553)) {
        throw `trigger must be 0 (plain switching) or a number of seconds from 0.1 to 6553, got '${js_string(value)}'`;
    }
    math_round(seconds * 10) / 10.0
}

// visspointTrigger(): the pulse time per channel, stored only (nothing is sent to the device)
fn trigger() {
    extend(#{
        exposes: ["1", "2", "3", "4"].map(|ep| e::numeric("trigger", access::STATE_SET).with_endpoint(ep)
            .with_label("Trigger").with_unit("s").with_value_min(0).with_value_max(6553).with_value_step(0.1)
            .with_description("Pulse time: turning the relay ON switches it off again after this many seconds. 0 = plain switching (ON holds until OFF). Changing the value only stores it, nothing is switched.")),
        to_zigbee: [#{
            key: ["trigger"],
            endpoints: ["1", "2", "3", "4"],
            convert_set: |key, value, meta| {
                let seconds = parse_trigger(value);
                let stored = if type_of(meta.device.meta) == "map" && type_of(meta.device.meta.visspointTrigger) == "map" {
                    meta.device.meta.visspointTrigger
                } else { #{} };
                stored[meta.endpoint_name] = seconds;
                #{ actions: [zcl::set_device_meta("visspointTrigger", stored)], state: #{ trigger: seconds } }
            },
        }],
        // fzLocal.visspoint_trigger_default: publishes the stored pulse time (0 by default)
        // whenever the published state does not show it
        from_zigbee: [#{
            cluster: "genOnOff",
            types: ["attributeReport", "readResponse"],
            convert: |msg, meta| {
                let property = postfix_with_endpoint_name("trigger", msg, meta);
                let seconds = trigger_of(meta.device, meta.state, js_string(msg.endpoint_name));
                let published = meta.state[property];
                if is_number(published) && published == seconds { return #{}; }
                let result = #{};
                result[property] = seconds;
                result
            },
        }],
    })
}

// tzLocal.visspoint_on_off: tz.on_off, except that ON without an explicit on_time is sent as On
// With Timed Off when a pulse time is stored for the channel; the relay state is read back after
// a pulse, in case its report was lost
fn on_off_pulse() {
    #{
        key: ["state", "on_time", "off_wait_time"],
        endpoints: ["1", "2", "3", "4"],
        convert_set: |key, value, meta| {
            let state = meta.message.state;
            let on = type_of(state) == "string" && state.to_lower() == "on";
            let seconds = trigger_of(meta.device, meta.state, meta.endpoint_name);
            let request = meta;
            if on && seconds > 0 && meta.message.on_time == () && meta.message.off_wait_time == () {
                request.message.on_time = seconds;
            }
            let result = tz::on_off().convert_set(key, value, request);
            let timer = "pulseReadTimer_" + meta.endpoint_name;
            result.actions.push(zcl::cancel_timers(timer));
            let on_time = js_number(if request.message.on_time == () { 0 } else { request.message.on_time });
            if on && on_time > 0 {
                result.actions.push(zcl::timer(timer, (on_time * 1000).to_int() + 2000,
                    zcl::optional(zcl::read("genOnOff", ["onOff"]))));
            }
            result
        },
    }
}

device(#{
    zigbee_model: ["visspoint-io4"],
    model: "visspoint-io4",
    vendor: "LibraSoft",
    description: "I/O module with 4 relays and 4 dry contact inputs",

    to_zigbee: [on_off_pulse()],
    extend: [
        device_endpoints(#{ endpoints: [["1", 1], ["2", 2], ["3", 3], ["4", 4]] }),
        on_off(#{ power_on_behavior: false, endpoint_names: ["1", "2", "3", "4"] }),
        trigger(),
        binary(#{ name: "input", cluster: "genBinaryInput", attribute: "presentValue", value_on: [true, 1], value_off: [false, 0], access: "STATE_GET", endpoint_name: "1", description: "Dry contact input: true = contact closed" }),
        binary(#{ name: "input", cluster: "genBinaryInput", attribute: "presentValue", value_on: [true, 1], value_off: [false, 0], access: "STATE_GET", endpoint_name: "2", description: "Dry contact input: true = contact closed" }),
        binary(#{ name: "input", cluster: "genBinaryInput", attribute: "presentValue", value_on: [true, 1], value_off: [false, 0], access: "STATE_GET", endpoint_name: "3", description: "Dry contact input: true = contact closed" }),
        binary(#{ name: "input", cluster: "genBinaryInput", attribute: "presentValue", value_on: [true, 1], value_off: [false, 0], access: "STATE_GET", endpoint_name: "4", description: "Dry contact input: true = contact closed" }),
    ],
});
