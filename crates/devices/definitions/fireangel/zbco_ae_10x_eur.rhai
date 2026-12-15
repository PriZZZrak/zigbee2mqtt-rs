// FireAngel ZBCO-AE-10X-EUR — CO alarm
// Port of the zigbee-herdsman-converters definition (src/devices/fireangel.ts, "ZBCO-AE-10X-EUR").
//
// `fireangel_co_test` publishes `test` from zone status bits 5 and 9 and, while a test runs,
// `test: false` 8 s after the last notification (its `setTimeout`, cleared by the next one).

fn test_active(msg) {
    let zone_status = msg.data.zonestatus;
    (zone_status & (1 << 5)) != 0 || (zone_status & (1 << 9)) != 0
}

device(#{
    fingerprint: [#{ model_id: "Alarm_SD_Device", manufacturer_name: "Fireangel" }],
    model: "ZBCO-AE-10X-EUR",
    vendor: "FireAngel",
    description: "CO alarm",

    exposes: [
        e::binary("alarm", access::STATE, true, false).with_description("CO alarm active"),
        e::binary("test", access::STATE, true, false).with_description("Self-test in progress"),
        e::carbon_monoxide(),
        e::tamper(),
        e::battery_low(),
    ],

    from_zigbee: [
        fz::ias_carbon_monoxide_alarm_1(),
        #{
            cluster: "ssIasZone",
            types: ["commandStatusChangeNotification"],
            convert: |msg, meta| #{ test: test_active(msg) },
        },
    ],

    responders: [#{
        cluster: "ssIasZone",
        types: ["commandStatusChangeNotification"],
        respond: |msg, meta| {
            let actions = [zcl::cancel_timers("test")];
            if test_active(msg) {
                actions.push(zcl::timer("test", 8000, zcl::publish_state(#{ test: false })));
            }
            actions
        },
    }],

    configure: [
        // a failure is only logged (`console.error`)
        zcl::attempt([
            zcl::bind("ssIasZone", #{ endpoint: 1 }),
            zcl::bind("ssIasWd", #{ endpoint: 1 }),
        ]),
    ],
});
