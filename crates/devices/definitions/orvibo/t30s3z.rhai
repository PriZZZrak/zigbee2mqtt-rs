// ORVIBO T30S3Z — Three-button Zigbee scene switch
// Port of the zigbee-herdsman-converters definition (src/devices/orvibo.ts, "T30S3Z").

device(#{
    zigbee_model: ["d0d2422bbf3a4982b31ea843bfedb559"],
    model: "T30S3Z",
    vendor: "ORVIBO",
    description: "Three-button Zigbee scene switch",
    // fzLocal.t30s3zButton: frames of cluster 23, byte 3 the button
    from_zigbee: [
        #{
            cluster: "23",
            types: ["raw"],
            convert: |msg, meta| {
                let d = msg.data.raw;
                if d.len() < 6 || d[0] != 0x19 || d[2] != 0x08 || d[4] != 0 || d[5] != 0 { return (); }
                let actions = ["top_click", "middle_click", "bottom_click"];
                let i = d[3] - 1;
                if i >= 0 && i < actions.len() { #{ action: actions[i] } } else { () }
            },
        },
    ],
    to_zigbee: [],

    exposes: [
        e::action(["top_click", "middle_click", "bottom_click"]),
    ],
});
