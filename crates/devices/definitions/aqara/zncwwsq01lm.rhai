// Aqara ZNCWWSQ01LM — Smart pet feeder C1
// Port of the zigbee-herdsman-converters definition (src/devices/lumi.ts, "ZNCWWSQ01LM").

import "mcu";

// feederDaysLookup
fn days() {
    #{ "127": "everyday", "31": "workdays", "96": "weekend", "1": "mon", "2": "tue", "4": "wed", "8": "thu",
       "16": "fri", "32": "sat", "64": "sun", "85": "mon-wed-fri-sun", "42": "tue-thu-sat" }
}

// "7f13000100,..": days, hour, minute, size and a 0 in hexadecimal
fn decode_schedule(text) {
    let schedule = [];
    for entry in text.split(",") {
        if entry == "//" { continue; }
        let bytes = buffer::from_hex(entry);
        let item = #{ days: get_from_lookup(if bytes.len() > 0 { bytes[0] }, days()) };
        for field in [["hour", 1], ["minute", 2], ["size", 3]] {
            if bytes.len() > field[1] { item[field[0]] = bytes[field[1]]; }
        }
        schedule.push(item);
    }
    schedule
}

fn encode_schedule(schedule) {
    let entries = [];
    for item in schedule {
        let day = 0x7f;
        for name in days().keys() { if days()[name] == item.days { day = parse_int(name); } }
        entries.push(buffer::from([day, item.hour ?? 0, item.minute ?? 0, item.size ?? 0, 0]).to_hex());
    }
    buffer::from_utf8(join(entries, ",")) + buffer::from([0])
}

// lumi.fromZigbee.lumi_feeder
fn fz_feeder() {
    #{ cluster: "manuSpecificLumi", types: ["attributeReport", "readResponse"],
       convert: |msg, meta| {
           let frame = mcu::received(msg);
           if frame == () { return #{}; }
           let value = frame.value;
           switch frame.attribute {
               0x04150055 => #{ feed: "" },
               0x041502bc => {
                   let report = value.to_latin1();
                   let result = #{ feeding_size: js_parse_int(report.sub_string(3, 1)) };
                   let source = js_parse_int(report.sub_string(0, 2));
                   if !source.is_nan() && source in [0.0, 1.0, 2.0] {
                       result.feeding_source = ["schedule", "manual", "remote"][source.to_int()];
                   }
                   result
               },
               0x0d680055 => #{ portions_per_day: value.read_uint16_be(0) },
               0x0d690055 => #{ weight_per_day: value.read_uint32_be(0) },
               0x0d0b0055 => #{ error: get_from_lookup(value.read_uint8(0), #{ "1": true, "0": false }) },
               0x080008c8 => #{ schedule: decode_schedule(value.to_latin1()) },
               0x04170055 => #{ led_indicator: get_from_lookup(value.read_uint8(0), #{ "1": "ON", "0": "OFF" }) },
               0x04160055 => #{ child_lock: get_from_lookup(value.read_uint8(0), #{ "1": "LOCK", "0": "UNLOCK" }) },
               0x04180055 => #{ mode: get_from_lookup(value.read_uint8(0), #{ "1": "schedule", "0": "manual" }) },
               0x0e5c0055 => #{ serving_size: value.read_uint8(0) },
               0x0e5f0055 => #{ portion_weight: value.read_uint8(0) },
               _ => #{},
           }
       } }
}

// lumi.toZigbee.lumi_feeder
fn tz_feeder() {
    #{ key: ["feed", "schedule", "led_indicator", "child_lock", "mode", "serving_size", "portion_weight"],
       convert_set: |key, value, meta| {
           let action = switch key {
               "feed" => mcu::send(meta, 0x04150055, 1, 1),
               "schedule" => {
                   let bytes = encode_schedule(value);
                   mcu::send(meta, 0x080008c8, bytes, bytes.len())
               },
               "led_indicator" => mcu::send(meta, 0x04170055, get_from_lookup(value, [["ON", 1], ["OFF", 0]]), 1),
               "child_lock" => mcu::send(meta, 0x04160055, get_from_lookup(value, [["UNLOCK", 0], ["LOCK", 1]]), 1),
               "mode" => mcu::send(meta, 0x04180055, get_from_lookup(value, [["manual", 0], ["schedule", 1]]), 1),
               "serving_size" => mcu::send(meta, 0x0e5c0055, js_number(value), 4),
               "portion_weight" => mcu::send(meta, 0x0e5f0055, js_number(value), 4),
           };
           let state = #{};
           state[key] = value;
           #{ actions: [action], state: state }
       } }
}

device(#{
    zigbee_model: ["aqara.feeder.acn001"],
    model: "ZNCWWSQ01LM",
    vendor: "Aqara",
    description: "Smart pet feeder C1",
    white_label: [
        #{ vendor: "Aqara", model: "PETC1-M01" },
    ],
    ota: true,

    exposes: [
        e::enum_("feed", access::STATE_SET, ["", "START"]).with_description("Start feeding"),
        e::enum_("feeding_source", access::STATE, ["schedule", "manual", "remote"]).with_description("Feeding source"),
        e::numeric("feeding_size", access::STATE).with_unit("portion").with_description("Feeding size"),
        e::numeric("portions_per_day", access::STATE).with_description("Portions per day"),
        e::numeric("weight_per_day", access::STATE).with_unit("g").with_description("Weight per day"),
        e::binary("error", access::STATE, true, false).with_description("Indicates whether there is an error with the feeder"),
        e::list("schedule", access::STATE_SET, e::composite("dayTime", "dayTime", access::STATE_SET).with_label("DayTime").with_feature(e::enum_("days", access::STATE_SET, ["everyday", "workdays", "weekend", "mon", "tue", "wed", "thu", "fri", "sat", "sun", "mon-wed-fri-sun", "tue-thu-sat"])).with_feature(e::numeric("hour", access::STATE_SET)).with_feature(e::numeric("minute", access::STATE_SET)).with_feature(e::numeric("size", access::STATE_SET))).with_description("Feeding schedule"),
        e::binary("led_indicator", access::STATE_SET, "ON", "OFF").with_label("Disable LED at night").with_description("LED indicator will be disabled every day from 21:00 to 09:00").with_category("config"),
        e::child_lock(),
        e::enum_("mode", access::STATE_SET, ["schedule", "manual"]).with_description("Feeding mode"),
        e::numeric("serving_size", access::STATE_SET).with_unit("portion").with_description("One serving size").with_category("config").with_value_min(1).with_value_max(10),
        e::numeric("portion_weight", access::STATE_SET).with_unit("g").with_description("Portion weight").with_category("config").with_value_min(1).with_value_max(20),
    ],

    from_zigbee: [
        fz_feeder(),
    ],
    to_zigbee: [
        tz_feeder(),
    ],

    extend: [
        lumi::manu_specific_cluster(),
        lumi::zigbee_ota(),
        force_power_source("Mains (single phase)"),
    ],

    configure: [
        zcl::read("manuSpecificLumi", [0xfff1], #{ manufacturer_code: lumi::MANUFACTURER_CODE, endpoint: 1 }),
    ],
});
