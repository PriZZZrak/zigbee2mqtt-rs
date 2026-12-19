// Philips 9290035639 — Hue Secure contact sensor
// Port of the zigbee-herdsman-converters definition (src/devices/philips.ts, "9290035639").

// philips.m.contact()
fn contact() {
    let cluster = "manuSpecificPhilipsContact";
    let reporting = |attribute| zcl::setup_reporting(#{
        cluster: cluster, attribute: attribute, config: #{ min: 0, max: "4_HOURS", change: 1 }, access: "GET",
    });
    extend(#{
        exposes: [
            e::contact().with_access(access::STATE_GET),
            e::tamper().with_access(access::STATE_GET),
            e::numeric("contact_last_changed", access::STATE_GET).with_unit("s")
                .with_description("Time (in seconds) since when contact was last changed."),
            e::numeric("tamper_last_changed", access::STATE_GET).with_unit("s")
                .with_description("Time (in seconds) since when tamper was last changed."),
        ],
        from_zigbee: [
            #{ cluster: cluster, types: ["attributeReport", "readResponse"],
               convert: |msg, meta| {
                   let data = msg.data;
                   let payload = #{};
                   // 0 = closed, 1 = open
                   if data.contact != () { payload.contact = data.contact == 0; }
                   if data.tamper != () { payload.tamper = data.tamper > 0; }
                   // tenths of a second
                   if data.contactLastChange != () { payload.contact_last_changed = math_round(data.contactLastChange / 10.0); }
                   if data.tamperLastChange != () { payload.tamper_last_changed = math_round(data.tamperLastChange / 10.0); }
                   payload
               } },
            // before the sensor is configured again, which unbinds genOnOff
            #{ cluster: "genOnOff", types: ["commandOff", "commandOn"],
               convert: |msg, meta| #{ contact: msg.type == "commandOff" } },
        ],
        to_zigbee: [philips::contact_reads()],
        configure: [
            // the times come with every report
            reporting.call("contact"),
            reporting.call("tamper"),
            zcl::unbind_if_bound("genOnOff", #{ endpoint: 2 }),
        ],
    })
}

device(#{
    zigbee_model: ["SOC001"],
    model: "9290035639",
    vendor: "Philips",
    description: "Hue Secure contact sensor",

    extend: [
        custom_cluster("manuSpecificPhilipsContact", 64518, #{ "contact": #{ id: 256, type: 48, write: true, max: 255 }, "contactLastChange": #{ id: 257, type: 35, write: true, max: 4294967295 }, "tamper": #{ id: 258, type: 48, write: true, max: 255 }, "tamperLastChange": #{ id: 259, type: 35, write: true, max: 4294967295 } }, #{ manufacturer_code: 4107 }),
        contact(),
        battery(#{ percentage: true, low_status: false, voltage_reporting: false, percentage_reporting: true }),
        identify(),
    ],
});
