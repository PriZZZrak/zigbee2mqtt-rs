// Philips 929002398602 — Hue dimmer switch gen 2
// Port of the zigbee-herdsman-converters definition (src/devices/philips.ts, "929002398602").
// The buttons arrive as `hueNotification` of herdsman-converters' `manuSpecificPhilips` cluster
// (philips.m.addManuSpecificPhilipsCluster), decoded by philips.fz.hue_dimmer_switch. The
// fz.ignore_command_* converters only skip herdsman's "no converter" log and are left out.

// philips.fz.hue_dimmer_switch (src/lib/philips.ts)
fn fz_hue_dimmer_switch() {
    #{ cluster: "manuSpecificPhilips", types: ["commandHueNotification"],
       options: [e::simulated_brightness()],
       convert: |msg, meta| {
           if already_processed(msg, meta) { return (); }
           // an unknown button or type is `undefined` in herdsman's template string
           let button = switch msg.data.button { 1 => "on", 2 => "up", 3 => "down", 4 => "off", _ => "undefined" };
           let type = switch msg.data.type {
               0 => "press", 1 => "hold", 2 => "press_release", 3 => "hold_release", _ => "undefined"
           };
           let payload = #{ action: button + "_" + type };

           // duration; herdsman compares with "release", which no type is, so only a hold has one
           let start_key = "press_start_" + msg.endpoint;
           if type == "press" {
               store_put(meta, start_key, date_now());
           } else if type == "hold" {
               let start = store_get(meta, start_key);
               // no press seen: Date.now() - undefined is NaN, published as null
               payload.action_duration = if type_of(start) == "()" { () } else { (date_now() - start) / 1000.0 };
           }

           // simulated brightness; `type !== "release"` always holds (see above)
           let opts = meta.options.simulated_brightness;
           if js_truthy(opts) && (button == "down" || button == "up") {
               let delta_opts = if type_of(opts) == "map" && type_of(opts.delta) != "()" { opts.delta } else { 35 };
               let delta = if button == "up" { delta_opts } else { delta_opts * -1 };
               let brightness_key = "brightness_" + msg.endpoint;
               let brightness = store_get(meta, brightness_key, 255) + delta;
               // utils.numberWithinRange(brightness, 0, 255)
               if brightness > 255 { brightness = 255; } else if brightness < 0 { brightness = 0; }
               payload.brightness = brightness;
               payload.action_brightness_delta = delta;
               store_put(meta, brightness_key, brightness);
           }
           payload
       } }
}

device(#{
    zigbee_model: ["RWL022"],
    model: "929002398602",
    vendor: "Philips",
    description: "Hue dimmer switch gen 2",
    ota: true,

    extend: [
        // philips.m.addManuSpecificPhilipsCluster()
        custom_cluster("manuSpecificPhilips", 0xfc00,
            #{ config: #{ id: 0x0031, type: "bitmap16", write: true } },
            #{ manufacturer_code: 0x100b, commands_response: #{
                hueNotification: #{ id: 0x00, parameters: [
                    #{ name: "button", type: "uint8", max: 0xff },
                    #{ name: "unknown1", type: "uint24", max: 0xffffff },
                    #{ name: "type", type: "uint8", max: 0xff },
                    #{ name: "unknown2", type: "uint8", max: 0xff },
                    #{ name: "time", type: "uint8", max: 0xff },
                    #{ name: "unknown3", type: "uint8", max: 0xff },
                ] },
            } }),
    ],

    from_zigbee: [fz_hue_dimmer_switch(), fz::battery(), fz::command_recall()],

    exposes: [
        e::battery(),
        e::action([
            "on_press", "on_hold", "on_press_release", "on_hold_release",
            "off_press", "off_hold", "off_press_release", "off_hold_release",
            "up_press", "up_hold", "up_press_release", "up_hold_release",
            "down_press", "down_hold", "down_press_release", "down_hold_release",
            "recall_0", "recall_1",
        ]),
    ],

    configure: [
        zcl::bind("genOnOff", #{ endpoint: 1 }),
        zcl::bind("genLevelCtrl", #{ endpoint: 1 }),
        zcl::bind("manuSpecificPhilips", #{ endpoint: 1 }),
        zcl::bind("genPowerCfg", #{ endpoint: 1 }),
        zcl::write("genBasic", 0x0031, "bitmap16", 0x000b,
            #{ manufacturer_code: 0x100b, disable_default_response: true, endpoint: 1 }),
        zcl::report("genPowerCfg", "batteryPercentageRemaining", 3600, 65000, 0, #{ endpoint: 1 }),
        zcl::read("genPowerCfg", ["batteryPercentageRemaining"], #{ endpoint: 1 }),
    ],
});
