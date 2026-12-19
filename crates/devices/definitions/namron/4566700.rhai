// Namron 4566700 — Namron Edge Dimmer
// Port of the zigbee-herdsman-converters definition (src/devices/namron.ts, "4566700").

device(#{
    zigbee_model: ["4512782", "4512781", "4566700", "4566701"],
    model: "4566700",
    vendor: "Namron",
    description: "Namron Edge Dimmer",
    white_label: [
        #{ vendor: "Namron", model: "4566701", description: "Namron Edge Dimmer (black)", fingerprint: [#{ model_id: "4566701" }] },
    ],
    ota: true,

    exposes: [
        e::text("firmware_version", access::STATE),
        e::text("firmware_date", access::STATE),
    ],

    from_zigbee: [
        #{ cluster: "genBasic", types: ["attributeReport", "readResponse"],
           convert: |msg, meta| {
               let result = #{};
               if msg.data.swBuildId != () { result.firmware_version = msg.data.swBuildId; }
               if msg.data.dateCode != () { result.firmware_date = msg.data.dateCode; }
               result
           } },
    ],

    extend: [
        light(#{ effect: false, configure_reporting: true, power_on_behavior: false }),
        electricity_meter(#{ voltage: false, current: false, configure_reporting: true }),
        numeric(#{ name: "min_brightness", cluster: "genLevelCtrl", attribute: #{ id: 40960, type: 32 }, description: "genLevelCtrl 0xA000 (minimumBrightness).", unit: "%", value_min: 1, value_max: 50, access: "ALL", entity_category: "config", disable_default_response: true }),
        numeric(#{ name: "max_brightness", cluster: "genLevelCtrl", attribute: #{ id: 40963, type: 32 }, description: "genLevelCtrl 0xA003 (devicemaxlevel).", unit: "%", value_min: 51, value_max: 100, access: "ALL", entity_category: "config", disable_default_response: true }),
        numeric(#{ name: "dimming_speed", cluster: "genLevelCtrl", attribute: #{ id: 40966, type: 32 }, description: "genLevelCtrl 0xA006 (transtiontimezigbee).", value_min: 0, value_max: 30, access: "ALL", entity_category: "config", disable_default_response: true }),
        numeric(#{ name: "move_rate_zigbee", cluster: "genLevelCtrl", attribute: #{ id: 40968, type: 32 }, description: "genLevelCtrl 0xA008 (moveratezigbee).", value_min: 0, value_max: 30, access: "ALL", entity_category: "config", disable_default_response: true }),
        numeric(#{ name: "transition_time_physical", cluster: "genLevelCtrl", attribute: #{ id: 40965, type: 32 }, description: "genLevelCtrl 0xA005 (transitiontimephysical) - dimming speed when using the physical dial. Matches the Namron Simplify app's \"Transition Time Physical\" (0-10). Confirmed working write on real hardware.", value_min: 0, value_max: 10, access: "ALL", entity_category: "config", disable_default_response: true }),
        numeric(#{ name: "move_rate_physical", cluster: "genLevelCtrl", attribute: #{ id: 40967, type: 32 }, description: "genLevelCtrl 0xA007 (moveratephysical) - move rate when using the physical dial. Matches the Namron Simplify app's \"Move rate Physical\" (0-10). Confirmed working write on real hardware.", value_min: 0, value_max: 10, access: "ALL", entity_category: "config", disable_default_response: true }),
        numeric(#{ name: "start_brightness", cluster: "genLevelCtrl", attribute: "onLevel", description: "genLevelCtrl 0x0011 (onLevel) - brightness level the light goes to when turned on. Write must explicitly use disableDefaultResponse:false or the device silently reverts to the ZCL \"previous\" sentinel within ~1s. Confirmed stable (no reset) for 4+ minutes on real hardware.", unit: "%", value_min: 1, value_max: 100, scale: 2.54, precision: 0, access: "ALL", entity_category: "config", disable_default_response: false }),
        enum_lookup(#{ name: "screen_on_time", cluster: "genLevelCtrl", attribute: #{ id: 40961, type: 32 }, lookup: [["always_on", 0], ["10s", 10], ["30s", 30], ["60s", 60]], description: "genLevelCtrl 0xA001 (screenConstantTime), raw value is a seconds count (0/10/30/60).", access: "ALL", entity_category: "config", disable_default_response: true }),
        numeric(#{ name: "display_brightness", cluster: "genLevelCtrl", attribute: #{ id: 40962, type: 32 }, description: "genLevelCtrl 0xA002 (backlight). Equivalent of the Edge Thermostat panel_brightness.", value_min: 0, value_max: 100, access: "ALL", entity_category: "config", disable_default_response: true }),
        extend(#{ configure: [
            zcl::bind("genBasic", #{ endpoint: 1 }),
            zcl::bind("genOta", #{ endpoint: 1 }),
            zcl::bind("genOnOff", #{ endpoint: 1 }),
            zcl::bind("genLevelCtrl", #{ endpoint: 1 }),
            zcl::optional(zcl::read("genBasic", ["swBuildId", "dateCode"], #{ endpoint: 1 })),
        ] }),
    ],
});
