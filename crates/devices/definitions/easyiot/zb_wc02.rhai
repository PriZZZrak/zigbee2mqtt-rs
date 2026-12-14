// easyiot ZB-WC02 — Dooya Curtain Motor Controller
// Port of the zigbee-herdsman-converters definition (src/devices/easyiot.ts, "ZB-WC02").

import "local";

device(#{
    fingerprint: [
        #{ model_id: "ZB-WC02", manufacturer_name: "easyiot" },
    ],
    model: "ZB-WC02",
    vendor: "easyiot",
    description: "Dooya Curtain Motor Controller",

    exposes: [
        e::text("last_received_command", access::STATE).with_description("Received dooya curtain command"),
        e::text("send_command", access::SET).with_description("Send the Dooya unified serial protocol to set non-standard functions,                     such as travel limits, etc. This protocol is provided by Dooya."),
    ],

    from_zigbee: [local::fz_tunnel_hex("last_received_command")],
    to_zigbee: [local::tz_send_command(), local::tz_serial_config()],

    extend: [
        window_covering(#{ controls: ["lift"], configure_reporting: true }),
    ],
});
