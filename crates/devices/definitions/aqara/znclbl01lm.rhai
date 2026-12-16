// Aqara ZNCLBL01LM — Curtain driver E1
// Port of the zigbee-herdsman-converters definition (src/devices/lumi.ts, "ZNCLBL01LM").
// 'lumi.curtain.acn003' is the CN version (ZNCLBL01LM), 'lumi.curtain.agl001' the global one
// (CM-M01). The terminal position bookkeeping and the firmware version of attribute 238 are
// native (`lumi::fz_specific()`).

import "curtain";

const LUMI = #{ manufacturer_code: 0x115f };

fn tz_lumi_get(key, attribute) {
    #{ key: [key], convert_get: |key, meta| [zcl::read("manuSpecificLumi", [attribute], global::LUMI)] }
}

// lumi_curtain_hooks_lock
fn tz_hooks_lock() {
    #{ key: ["hooks_lock"],
       convert_set: |key, value, meta| #{
           actions: [zcl::write("manuSpecificLumi", 1063, "uint8", get_from_lookup(value, #{ UNLOCK: 0, LOCK: 1 }), global::LUMI)],
           state: #{ hooks_lock: value },
       } }
}

device(#{
    zigbee_model: ["lumi.curtain.acn003", "lumi.curtain.agl001"],
    model: "ZNCLBL01LM",
    vendor: "Aqara",
    description: "Curtain driver E1",
    white_label: [#{ vendor: "Aqara", model: "CM-M01" }, #{ vendor: "Aqara", model: "CM-M01R" }],
    ota: true,

    exposes: [
        e::cover().with_position().set_access("state", access::ALL),
        e::binary("hand_open", access::ALL, true, false).with_description("Pulling curtains by hand starts the motor"),
        e::enum_("limits_calibration", access::SET, ["start", "end", "reset"]).with_description("Calibrate the position limits"),
        e::battery().with_access(access::STATE_GET),
        e::battery_voltage().with_access(access::STATE_GET),
        e::device_temperature(),
        e::illuminance(),
        e::action(["manual_open", "manual_close"]),
        e::enum_("motor_state", access::STATE, ["stopped", "opening", "closing", "pause"]).with_description("Motor state"),
        e::binary("running", access::STATE, true, false).with_description("Whether the motor is moving or not"),
        e::enum_("hooks_lock", access::STATE_SET, ["LOCK", "UNLOCK"]).with_description("Lock the curtain driver hooks"),
        e::enum_("hooks_state", access::STATE_GET, ["unlocked", "locked", "locking", "unlocking"]).with_description("Hooks state"),
        e::numeric("target_position", access::STATE).with_unit("%").with_description("Target position"),
        e::enum_("power_source", access::STATE_GET, ["battery", "dc_source"]).with_description("The current power source"),
        e::binary("charging", access::STATE_GET, true, false).with_description("The current charging state"),
    ],

    from_zigbee: [fz::battery(), lumi::fz_curtain_position_tilt(), lumi::fz_specific(), fz::power_source()],
    to_zigbee: [
        lumi::tz_curtain_position_state(),
        // lumi_curtain_battery_voltage
        tz_lumi_get("voltage", 0x040b),
        tz_hooks_lock(),
        // lumi_curtain_hooks_state
        tz_lumi_get("hooks_state", 0x0428),
        lumi::tz_curtain_hand_open(),
        curtain::tz_limits_calibration(),
        tz::power_source(),
        tz::battery_percentage_remaining(),
    ],

    configure: [
        // the real firmware version, which replaces the one genBasic and genOta advertise
        // (zigbee2mqtt#15745)
        zcl::read("manuSpecificLumi", [0x00ee], #{ manufacturer_code: lumi::MANUFACTURER_CODE, endpoint: 1 }),
        zcl::read("genPowerCfg", ["batteryPercentageRemaining"], #{ endpoint: 1 }),
        zcl::read("manuSpecificLumi", [0x040b], #{ manufacturer_code: lumi::MANUFACTURER_CODE, endpoint: 1 }),
        zcl::read("manuSpecificLumi", [0x0428], #{ manufacturer_code: lumi::MANUFACTURER_CODE, endpoint: 1 }),
        zcl::read("genBasic", ["powerSource"], #{ endpoint: 1 }),
        zcl::read("closuresWindowCovering", ["currentPositionLiftPercentage"], #{ endpoint: 1 }),
    ],

    extend: [lumi::manu_specific_cluster(), lumi::zigbee_ota(), identify(#{ is_sleepy: true })],
});
