// Busch-Jaeger 6735/6736/6737 — Zigbee Light Link power supply/relay/dimmer/wall-switch
// Port of the zigbee-herdsman-converters definition (src/devices/busch_jaeger.ts, "6735/6736/6737").

device(#{
    zigbee_model: ["RM01", "RB01"],
    model: "6735/6736/6737",
    vendor: "Busch-Jaeger",
    description: "Zigbee Light Link power supply/relay/dimmer/wall-switch",
    endpoints: #{ row_1: 10, row_2: 11, row_3: 12, row_4: 13, relay: 18 },
    multi_endpoint: true,

    // If endpoint 18 is present, the module sits on a relay or dimmer: it is a dimmable light, and
    // the top rocker is hard-wired to it. Not every device has every action (1, 2 or 4 rocker
    // rows), herdsman lists them all; the recall actions come only with genScenes bound.
    exposes: |device, options| {
        let exposes = [];
        if is_dummy_device(device) || device.get_endpoint(18) != () {
            exposes += [e::light().with_brightness().with_endpoint("relay")];
        }
        exposes += [e::action([
                "off_row_1",
                "on_row_1",
                "brightness_step_down_row_1",
                "brightness_step_up_row_1",
                "brightness_stop_row_1",
                "off_row_2",
                "on_row_2",
                "brightness_step_down_row_2",
                "brightness_step_up_row_2",
                "brightness_stop_row_2",
                "off_row_3",
                "on_row_3",
                "brightness_step_down_row_3",
                "brightness_step_up_row_3",
                "brightness_stop_row_3",
                "off_row_4",
                "on_row_4",
                "brightness_step_down_row_4",
                "brightness_step_up_row_4",
                "brightness_stop_row_4",
                "recall_*_row_*",
        ])];
        exposes
    },

    from_zigbee: [fz::on_off(), fz::brightness(), fz::command_on(), fz::command_off(), fz::command_step(), fz::command_stop(), fz::command_recall()],
    to_zigbee: [tz::light_onoff_brightness(), tz::light_brightness_step(), tz::light_brightness_move()],

    extend: [
        extend(#{
            options: [e::numeric("state_poll_interval", access::SET).with_description("This device does not support state reporting so it is polled instead. The default poll interval is 60 seconds, set to -1 to disable.").with_value_min(-1)],
            // the relay / dimmer endpoint, when there is one
            poll: #{ interval: 60, option: "state_poll_interval", actions: [
                zcl::if_device(#{ endpoint: [18] }, [
                    zcl::read("genOnOff", ["onOff"], #{ endpoint: 18 }),
                    zcl::read("genLevelCtrl", ["currentLevel"], #{ endpoint: 18 }),
                ], []),
            ] },
        }),
    ],

    // These devices support only around 5 bindings: endpoint 18 (the light, polled) is never bound,
    // the top rocker (10) only without it.
    configure: [
        zcl::if_device(#{ endpoint: [18], not: true }, [
            zcl::if_device(#{ endpoint: [10] }, [zcl::bind("genLevelCtrl", #{ endpoint: 10 })], []),
        ], []),
        zcl::if_device(#{ endpoint: [11] }, [zcl::bind("genLevelCtrl", #{ endpoint: 11 })], []),
        zcl::if_device(#{ endpoint: [12] }, [zcl::bind("genLevelCtrl", #{ endpoint: 12 })], []),
        zcl::if_device(#{ endpoint: [13] }, [zcl::bind("genLevelCtrl", #{ endpoint: 13 })], []),
    ],
});
