// Tuya PJ-1203A — Bidirectional energy meter with 80A current clamp
// Port of the zigbee-herdsman-converters definition (src/devices/tuya.ts, "PJ-1203A").
//
// The meter sends each value of a channel in its own message, every `update_frequency`
// seconds. herdsman's `storeLocal.getPrivatePJ1203A` caches them per device and publishes a
// channel's values together once its set is complete (on its power factor, or with
// `late_energy_flow_x` on the channel's next energy flow, which a firmware bug sends one update
// late). Zero power or current is a channel without flow, published at once
// (`single_zero_remove` drops a single zero as a glitch). A gap in the Tuya sequence numbers
// (they grow by 256 per message and per time sync) drops the cached values. Here the cache is
// a map kept in the device store under "private_state"; its helpers are methods on it.

fn private_state(meta) {
    store_get(meta, "private_state", #{
        sign_a: (), sign_b: (), power_a: (), power_b: (), current_a: (), current_b: (),
        power_factor_a: (), power_factor_b: (), timestamp_a: (), timestamp_b: (),
        // Used to detect missing or misordered messages.
        last_seq: -99999,
        // Do all PJ-1203A increment seq by 256? If not, then this is the value that will have
        // to be customized.
        seq_inc: 256,
        // The last published signed powers, to recompute power_ab on the fly.
        pub_power_a: (), pub_power_b: (),
    })
}

fn option(options, key) {
    let v = options[key];
    if v != () { v } else { false }
}

// `recompute_power_ab(result)` on `this`, the cache
fn recompute_power_ab(result) {
    let modified = false;
    if "power_a" in result {
        this.pub_power_a = result.power_a * (if result.energy_flow_a == "producing" { -1 } else { 1 });
        modified = true;
    }
    if "power_b" in result {
        this.pub_power_b = result.power_b * (if result.energy_flow_b == "producing" { -1 } else { 1 });
        modified = true;
    }
    if modified && this.pub_power_a != () && this.pub_power_b != () {
        // Cancel and reapply the scaling by 10 to avoid floating-point rounding errors
        // such as 79.8 - 37.1 = 42.699999999999996
        result.power_ab = math_round(10 * this.pub_power_a + 10 * this.pub_power_b) / 10.0;
    }
    result
}

// `flush(result, channel, options)`: the channel's values into `result` when the set is
// complete, else discarded
fn flush(result, channel, options) {
    let sign = this[`sign_${channel}`];
    let power = this[`power_${channel}`];
    let current = this[`current_${channel}`];
    let power_factor = this[`power_factor_${channel}`];
    this[`sign_${channel}`] = ();
    this[`power_${channel}`] = ();
    this[`current_${channel}`] = ();
    this[`power_factor_${channel}`] = ();
    if sign != () && power != () && current != () && power_factor != () {
        if option(options, `signed_power_${channel}`) {
            result[`power_${channel}`] = sign * power;
            result[`energy_flow_${channel}`] = "sign";
        } else {
            let inverted = if option(options, `invert_energy_flow_${channel}`) { -1 } else { 1 };
            result[`power_${channel}`] = power;
            result[`energy_flow_${channel}`] = if sign * inverted >= 0 { "consuming" } else { "producing" };
        }
        result[`timestamp_${channel}`] = this[`timestamp_${channel}`];
        result[`current_${channel}`] = current;
        result[`power_factor_${channel}`] = power_factor;
        result = this.recompute_power_ab(result);
    }
    result
}

// a channel without flow: no energy flow datapoint, zero current and power, power factor 100
fn flush_zero(result, channel, options) {
    this[`sign_${channel}`] = 1;
    this[`power_${channel}`] = 0;
    this[`timestamp_${channel}`] = date_iso();
    this[`current_${channel}`] = 0;
    this[`power_factor_${channel}`] = 100;
    this.flush(result, channel, options)
}

// a single zero value is most likely a glitch: everything flushed as invalid
fn flush_null(result, channel, options) {
    this[`sign_${channel}`] = ();
    this[`power_${channel}`] = ();
    this[`current_${channel}`] = ();
    this[`power_factor_${channel}`] = ();
    this.flush(result, channel, options)
}

fn clear() {
    for key in ["sign", "power", "current", "power_factor", "zero_power", "zero_current"] {
        this[key + "_a"] = ();
        this[key + "_b"] = ();
    }
}

// power (`what` "power", 0.1 W) or current (`what` "current", mA) of a channel
fn measure(what, channel, divisor) {
    #{ from: |v, meta| {
        let p = private_state(meta);
        let result = #{};
        p[`${what}_${channel}`] = v / divisor;
        if what == "power" {
            p[`timestamp_${channel}`] = date_iso();
        }
        let zero = `zero_${what}_${channel}`;
        if v == 0 {
            if option(meta.options, "single_zero_remove") && !js_truthy(p[zero]) {
                log_info(`[PJ1203A] ${what} is zero, flushing one time`);
                result = p.flush_null(result, channel, meta.options);
            } else {
                result = p.flush_zero(result, channel, meta.options);
            }
            p[zero] = true;
        } else {
            p[zero] = false;
        }
        store_put(meta, "private_state", p);
        result
    } }
}

fn power_factor(channel) {
    #{ from: |v, meta| {
        let p = private_state(meta);
        let result = #{};
        p[`power_factor_${channel}`] = v;
        if !option(meta.options, `late_energy_flow_${channel}`) {
            result = p.flush(result, channel, meta.options);
        }
        store_put(meta, "private_state", p);
        result
    } }
}

fn energy_flow(channel) {
    #{ from: |v, meta| {
        let p = private_state(meta);
        let result = #{};
        p[`sign_${channel}`] = if v == 1 { -1 } else { 1 };
        if option(meta.options, `late_energy_flow_${channel}`) {
            result = p.flush(result, channel, meta.options);
        }
        store_put(meta, "private_state", p);
        result
    } }
}

// forward (`produced` false) or reverse energy, swapped by `invert_energy_flow_x`
fn energy(channel, produced) {
    #{ from: |v, meta| {
        let inverted = js_truthy(meta.options[`invert_energy_flow_${channel}`]);
        let key = if produced != inverted { `energy_produced_${channel}` } else { `energy_${channel}` };
        let result = #{};
        result[key] = v / 100.0;
        result
    } }
}

fn power_with_phase(phase) {
    e::numeric(`power_${phase}`, access::STATE).with_unit("W").with_description(`Instantaneous measured power (phase ${phase.to_upper()})`)
}

fn current_with_phase(phase) {
    e::numeric(`current_${phase}`, access::STATE).with_unit("A").with_description(`Instantaneous measured electrical current (phase ${phase.to_upper()})`)
}

fn power_factor_with_phase(phase) {
    e::numeric(`power_factor_${phase}`, access::STATE).with_unit("%").with_description(`Instantaneous measured power factor (phase ${phase.to_upper()})`)
}

fn energy_flow_with_phase(phase) {
    e::enum_(`energy_flow_${phase}`, access::STATE, ["consuming", "producing", "sign"]).with_description(`Direction of energy (phase ${phase.to_upper()})`)
}

fn energy_with_phase(phase) {
    e::numeric(`energy_${phase}`, access::STATE).with_unit("kWh").with_description(`Sum of consumed energy (phase ${phase.to_upper()})`)
}

fn energy_produced_with_phase(phase) {
    e::numeric(`energy_produced_${phase}`, access::STATE).with_unit("kWh").with_description(`Sum of produced energy (phase ${phase.to_upper()})`)
}

device(#{
    fingerprint: [
        #{ model_id: "TS0601", manufacturer_name: "_TZE204_81yrt3lo" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE284_81yrt3lo" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE28C1000000_81yrt3lo" },
    ],
    model: "PJ-1203A",
    vendor: "Tuya",
    description: "Bidirectional energy meter with 80A current clamp",

    options: [
        e::binary("late_energy_flow_a", access::SET, true, false).with_description("Delay channel A publication until the next energy flow update (default false)."),
        e::binary("late_energy_flow_b", access::SET, true, false).with_description("Delay channel B publication until the next energy flow update (default false)."),
        e::binary("signed_power_a", access::SET, true, false).with_description("Report energy flow direction for channel A using signed power (default false)."),
        e::binary("signed_power_b", access::SET, true, false).with_description("Report energy flow direction for channel B using signed power (default false)."),
        e::binary("invert_energy_flow_a", access::SET, true, false).with_description("Report energy flow direction inverted for channel A."),
        e::binary("invert_energy_flow_b", access::SET, true, false).with_description("Report energy flow direction inverted for channel B."),
        e::binary("single_zero_remove", access::SET, true, false).with_description("If true then single-zero power or current values will be disgarded. The default is false."),
    ],

    exposes: [
        e::ac_frequency(),
        e::voltage(),
        power_with_phase("a"),
        power_with_phase("b"),
        power_with_phase("ab"),
        current_with_phase("a"),
        current_with_phase("b"),
        power_factor_with_phase("a"),
        power_factor_with_phase("b"),
        energy_flow_with_phase("a"),
        energy_flow_with_phase("b"),
        energy_with_phase("a"),
        energy_with_phase("b"),
        energy_produced_with_phase("a"),
        energy_produced_with_phase("b"),
        e::numeric("update_frequency", access::STATE_SET).with_unit("s").with_description("Update frequency").with_value_min(3).with_value_max(60).with_preset("default", 10, "Default value"),
        // Timestamp a and b are basically equivalent to last_seen but they indicate when the
        // unsigned value of power_a and power_b were received. They can be several seconds in
        // the past if the publication was delayed because of the late_energy_flow options.
        e::text("timestamp_a", access::STATE).with_description("Timestamp at power measure (phase a)"),
        e::text("timestamp_b", access::STATE).with_description("Timestamp at power measure (phase b)"),
    ],

    multi_endpoint_skip: ["power_factor", "power_factor_phase_b", "power_factor_phase_c", "energy"],

    from_zigbee: [
        // PJ1203A_strict_fz_datapoints: the sequence check before `tuya.fz.datapoints` (below,
        // in `extend`)
        #{
            cluster: "manuSpecificTuya",
            types: ["commandDataResponse", "commandDataReport", "commandActiveStatusReport", "commandActiveStatusReportAlt"],
            convert: |msg, meta| {
                let p = private_state(meta);
                // Detect missing or re-ordered messages but allow duplicate messages.
                let expected = (p.last_seq + p.seq_inc) & 0xffff;
                let seq = msg.data.seq;
                if seq != expected && seq != p.last_seq {
                    log_debug(`[PJ1203A] Missing or re-ordered message detected: Got seq=${seq}, expected undefined`);
                    p.clear();
                }
                p.last_seq = seq;
                store_put(meta, "private_state", p);
            },
        },
        // PJ1203A_sync_time_increase_seq
        #{
            cluster: "manuSpecificTuya",
            types: ["commandMcuSyncTime"],
            convert: |msg, meta| {
                let p = private_state(meta);
                p.last_seq += p.seq_inc;
                store_put(meta, "private_state", p);
            },
        },
        // pj1203aIgnoreProprietary
        #{ cluster: "manuSpecificPJ1203A", types: ["commandUnknownD0", "commandUnknownD2"], convert: |msg, meta| () },
    ],

    extend: [
        tuya::base(),
        custom_cluster("manuSpecificPJ1203A", 0xe000, #{}, #{
            commands_response: #{
                "unknownD0": #{ id: 0xd0, parameters: [] },
                "unknownD2": #{ id: 0xd2, parameters: [] },
            },
        }),
        tuya::datapoints([
            [111, "ac_frequency", "divideBy100"],
            [112, "voltage", "divideBy10"],
            [101, (), measure("power", "a", 10.0)],
            [105, (), measure("power", "b", 10.0)],
            [113, (), measure("current", "a", 1000.0)],
            [114, (), measure("current", "b", 1000.0)],
            [110, (), power_factor("a")],
            [121, (), power_factor("b")],
            [102, (), energy_flow("a")],
            [104, (), energy_flow("b")],
            [115, (), #{ from: |v, meta| #{} }],
            [106, (), energy("a", false)],
            [108, (), energy("b", false)],
            [107, (), energy("a", true)],
            [109, (), energy("b", true)],
            [129, "update_frequency", "raw"],
        ]),
    ],
});
