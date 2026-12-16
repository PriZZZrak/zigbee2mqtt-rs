// Aqara ZNCLDJ01LM — Curtain controller C3
// Port of the zigbee-herdsman-converters definition (src/devices/lumi.ts, "ZNCLDJ01LM").
// The automatic calibration polls the status until each end is reached; a failed read ends it.

import "curtain";

device(#{
    zigbee_model: ["lumi.curtain.acn04"],
    model: "ZNCLDJ01LM",
    vendor: "Aqara",
    description: "Curtain controller C3",
    ota: true,

    exposes: [
        e::enum_("limits_calibration", access::SET, ["start", "end", "reset"]).with_description("Calibrate the position limits"),
        e::enum_("automatic_calibration", access::SET, ["calibrate"]).with_description("Performs an automatic calibration process similar to Aqara’s method to set curtain limits."),
    ],

    to_zigbee: [curtain::tz_limits_calibration(), curtain::tz_automatic_calibration()],

    extend: [
        lumi::manu_specific_cluster(),
        window_covering(#{ controls: ["lift"], cover_inverted: true, configure_reporting: true }),
        curtain::speed(),
        curtain::manual_open_close(),
        curtain::adaptive_pulling_speed(),
        curtain::manual_stop(),
        curtain::reverse(),
        curtain::status(),
        curtain::last_manual_operation(),
        curtain::position(),
        curtain::traverse_time(),
        curtain::calibration_status(),
        curtain::calibrated(),
        curtain::identify_beep(),
        identify(),
        lumi::zigbee_ota(),
    ],
});
