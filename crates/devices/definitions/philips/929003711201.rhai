// Philips 929003711201 — Hue Twilight sleep and wake-up light white
// Port of the zigbee-herdsman-converters definition (src/devices/philips.ts, "929003711201").

import "local";

device(#{
    zigbee_model: ["LGT001", "LGT002", "LGT003"],
    model: "929003711201",
    vendor: "Philips",
    description: "Hue Twilight sleep and wake-up light white",
    white_label: [
        #{ vendor: "Philips", model: "929003711301", description: "Hue Twilight sleep and wake-up light black", fingerprint: [#{ model_id: "LGT002" }] },
        #{ vendor: "Philips", model: "929003711401", description: "Hue Twilight sleep and wake-up light black", fingerprint: [#{ model_id: "LGT003" }] },
    ],
    ota: true,

    extend: [
        local::philips_cluster(),
        device_endpoints(#{ endpoints: [["switch", 1], ["back", 11], ["front", 12]] }),
        philips_light(#{ turns_off_at_brightness1: true, color_temp: #{ range: [153, 500] }, color: #{ modes: ["xy", "hs"], enhanced_hue: true }, endpoint_names: ["front"], effect: false, hue_effect: true }),
        philips_light(#{ turns_off_at_brightness1: true, color_temp: #{ range: [153, 500] }, color: #{ modes: ["xy", "hs"], enhanced_hue: true }, endpoint_names: ["back"], effect: false, hue_effect: true, gradient: true }),
        local::twilight_on_off(),
        identify(#{ endpoint_names: ["front", "back"] }),
    ],
});
