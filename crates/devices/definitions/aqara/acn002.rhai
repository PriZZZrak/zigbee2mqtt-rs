// Aqara ACN002 — Smart Toilet T1
// Port of the zigbee-herdsman-converters definition (src/devices/lumi.ts, "ACN002").

import "mcu";

const TEMPERATURES = ["Off", "Temp_31C", "Temp_33C", "Temp_35C", "Temp_37C", "Temp_39C"];

// The settings with their attribute and values by number: a switch is one byte, its values in
// the order 0, 1; a list four bytes
fn switches() {
    [["lid_switch", 0x04030055, ["CLOSE", "OPEN"]], ["seat_switch", 0x04040055, ["CLOSE", "OPEN"]],
     ["night_light", 0x04200055, ["OFF", "ON"]], ["foot_sensor_switch", 0x041a0055, ["OFF", "ON"]],
     ["auto_flush_after_leave", 0x041f0055, ["ON", "OFF"]], ["beeper_switch", 0x04220055, ["ON", "OFF"]],
     ["child_seat_mode", 0x04240055, ["OFF", "ON"]], ["pre_mist_switch", 0x04250055, ["OFF", "ON"]],
     ["auto_foam_on_sit", 0x04420055, ["OFF", "ON"]], ["auto_foam_on_leave", 0x04430055, ["OFF", "ON"]]]
}

fn lists() {
    [["seat_temp", 0x0e2f0055, global::TEMPERATURES],
     ["cleaning_mode", 0x0e300055, ["Stop", "Rear", "Rear_Moving", "Female", "Female_Moving", "Child"]],
     ["nozzle_position", 0x0e340055, ["Back", "Slightly_Back", "Middle", "Slightly_Front", "Front"]],
     ["water_pressure", 0x0e330055, ["Weak", "Slightly_Weak", "Middle", "Slightly_Strong", "Strong"]],
     ["water_temp", 0x0e320055, global::TEMPERATURES],
     ["dryer_temp", 0x0e350055, ["Off", "Normal", "Low", "Mid_Low", "Middle", "Mid_High", "High"]],
     ["nozzle_clean", 0x0e270055, ["Off", "Auto", "Manual"]]]
}

// The buttons with their attribute and the value sent
fn buttons() {
    [["stop_button", 0x04010055, 1], ["flush_big", 0x04070055, 1], ["flush_small", 0x04020055, 1], ["foam_shield", 0x04190055, 0]]
}

// lumi.fromZigbee.lumi_toilet
fn fz_toilet() {
    #{ cluster: "manuSpecificLumi", types: ["attributeReport", "readResponse"],
       convert: |msg, meta| {
           let result = #{};
           let frame = mcu::received(msg);
           if frame == () { return result; }
           if frame.attribute == 0x03010055 { return #{ occupancy_status: frame.value.read_uint8(0) == 1 }; }
           for setting in switches() {
               if setting[1] != frame.attribute { continue; }
               // the two inverted switches are ON for 0, the others for 1; any other value is OFF
               let value = frame.value.read_uint8(0);
               result[setting[0]] = if setting[2][0] == "ON" { on_off(value == 0) } else { setting[2][if value == 1 { 1 } else { 0 }] };
           }
           for setting in lists() {
               if setting[1] != frame.attribute { continue; }
               let value = frame.value.read_uint32_be(0);
               if value < setting[2].len() { result[setting[0]] = setting[2][value]; }
           }
           result
       } }
}

// lumi.toZigbee.lumi_toilet
fn tz_toilet() {
    let keys = [];
    for setting in switches() + lists() + buttons() { keys.push(setting[0]); }
    #{ key: keys,
       convert_set: |key, value, meta| {
           let action = ();
           for setting in switches() {
               if setting[0] != key { continue; }
               let values = [[setting[2][0], 0], [setting[2][1], 1]];
               action = mcu::send(meta, setting[1], get_from_lookup(value, values), 1);
           }
           for setting in lists() {
               if setting[0] != key { continue; }
               let values = [];
               for name in setting[2] { values.push([name.to_lower(), values.len()]); }
               action = mcu::send(meta, setting[1], get_from_lookup(value, values), 4);
           }
           for button in buttons() { if button[0] == key { action = mcu::send(meta, button[1], button[2], 1); } }
           let state = #{};
           state[key] = value;
           #{ actions: [action], state: state }
       } }
}

device(#{
    zigbee_model: ["aqara.toilet.acn002", "lumi.sen_gas.hrcn01"],
    model: "ACN002",
    vendor: "Aqara",
    description: "Smart Toilet T1",
    ota: true,

    exposes: [
        e::binary("lid_switch", access::STATE_SET, "OPEN", "CLOSE").with_description("Lid status"),
        e::binary("seat_switch", access::STATE_SET, "OPEN", "CLOSE").with_description("Seat status"),
        e::binary("night_light", access::STATE_SET, "ON", "OFF").with_description("Night light"),
        e::enum_("seat_temp", access::STATE_SET, ["Off", "Temp_31C", "Temp_33C", "Temp_35C", "Temp_37C", "Temp_39C"]).with_description("Seat heating temperature"),
        e::enum_("cleaning_mode", access::STATE_SET, ["Stop", "Rear", "Rear_Moving", "Female", "Female_Moving", "Child"]).with_description("Cleaning mode"),
        e::enum_("water_temp", access::STATE_SET, ["Off", "Temp_31C", "Temp_33C", "Temp_35C", "Temp_37C", "Temp_39C"]).with_description("Cleaning water temperature"),
        e::enum_("water_pressure", access::STATE_SET, ["Weak", "Slightly_Weak", "Middle", "Slightly_Strong", "Strong"]).with_description("Water pressure"),
        e::enum_("nozzle_position", access::STATE_SET, ["Back", "Slightly_Back", "Middle", "Slightly_Front", "Front"]).with_description("Nozzle position"),
        e::enum_("dryer_temp", access::STATE_SET, ["Off", "Normal", "Low", "Mid_Low", "Middle", "Mid_High", "High"]).with_description("Dryer wind temperature"),
        e::enum_("nozzle_clean", access::STATE_SET, ["Off", "Auto", "Manual"]).with_description("Nozzle self-cleaning"),
        e::binary("occupancy_status", access::STATE, true, false).with_description("Occupancy status"),
        e::enum_("stop_button", access::SET, ["STOP"]).with_description("Stop operation"),
        e::enum_("flush_big", access::SET, ["FLUSH"]).with_description("Full flush"),
        e::enum_("flush_small", access::SET, ["FLUSH"]).with_description("Small flush"),
        e::enum_("foam_shield", access::SET, ["RELEASE"]).with_description("Release splash-proof foam"),
        e::binary("pre_mist_switch", access::STATE_SET, "ON", "OFF").with_description("Pre-mist when sitting").with_category("config"),
        e::binary("auto_foam_on_sit", access::STATE_SET, "ON", "OFF").with_description("Automatic foam when sitting").with_category("config"),
        e::binary("auto_foam_on_leave", access::STATE_SET, "ON", "OFF").with_description("Automatic foam when leaving").with_category("config"),
        e::binary("child_seat_mode", access::STATE_SET, "ON", "OFF").with_description("Child seat mode").with_category("config"),
        e::binary("foot_sensor_switch", access::STATE_SET, "ON", "OFF").with_description("Foot sensor").with_category("config"),
        e::binary("auto_flush_after_leave", access::STATE_SET, "ON", "OFF").with_description("Auto flush after leaving").with_category("config"),
        e::binary("beeper_switch", access::STATE_SET, "ON", "OFF").with_description("Beeper sound").with_category("config"),
    ],

    from_zigbee: [
        fz_toilet(),
    ],
    to_zigbee: [
        tz_toilet(),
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
