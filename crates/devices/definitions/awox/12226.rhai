// AwoX 12226 — Dimmable filament lamp
// Port of the zigbee-herdsman-converters definition (src/devices/awox.ts, "12226").

device(#{
    zigbee_model: ["ESMLFzm_w6_Dimm"],
    fingerprint: [
        #{ type: "Router", manufacturer_name: "AwoX", model_id: "TLSR82xx", hardware_version: 0, sw_build_id: "0122052017", endpoints: [#{ id: 1, profile_id: 260, device_id: 257, input_clusters: [0, 3, 4, 5, 6, 8, 768, 4096, 64599, 10], output_clusters: [6] }, #{ id: 3, profile_id: 4751, device_id: 257, input_clusters: [65360, 65361], output_clusters: [65360, 65361] }, #{ id: 242, profile_id: 41440, device_id: 97, input_clusters: [], output_clusters: [33] }] },
    ],
    model: "12226",
    vendor: "AwoX",
    description: "Dimmable filament lamp",
    white_label: [
        #{ vendor: "EGLO", model: "12226" },
        #{ vendor: "EGLO", model: "12224", description: "G95 globe dimmable filament bulb, 2200K" },
    ],

    extend: [
        light(#{ level_config: #{ features: ["current_level_startup"] } }),
    ],
});
