// Alecto SMART-SMOKE10 — Smoke detector
// Port of the zigbee-herdsman-converters definition (src/devices/alecto.ts, "SMART-SMOKE10").
// legacy.fz/tz.tuya_alecto_smoke in Rhai: the first datapoint of a message.

const CHECKING_RESULTS = ["checking", "check_success", "check_failure", "others"];
const BATTERY_STATES = ["low", "middle", "high"];

// `lookup[value]`: `()` when undefined, so the key is left out
fn lookup(names, value) { if type_of(value) == "i64" && value >= 0 && value < names.len() { names[value] } else { () } }

fn payload(key, value) { let result = #{}; if value != () { result[key] = value; } result }

device(#{
    fingerprint: [
        #{ model_id: "tbrwrfv\u0000", manufacturer_name: "_TYST11_qtbrwrfv" },
        #{ model_id: "TS0601", manufacturer_name: "_TZE200_qtbrwrfv" },
    ],
    model: "SMART-SMOKE10",
    vendor: "Alecto",
    description: "Smoke detector",

    exposes: [
        e::enum_("smoke_state", access::STATE, ["alarm", "normal"]),
        e::enum_("battery_state", access::STATE, ["low", "middle", "high"]).with_category("diagnostic"),
        e::enum_("checking_result", access::STATE, ["checking", "check_success", "check_failure", "others"]),
        e::numeric("smoke_value", access::STATE),
        e::numeric("battery", access::STATE),
        e::binary("lifecycle", access::STATE, true, false),
        e::binary("self_checking", access::STATE_SET, true, false),
        e::binary("silence", access::STATE_SET, true, false),
    ],

    from_zigbee: [
        #{ cluster: "manuSpecificTuya", types: ["commandDataResponse", "commandDataReport"],
           convert: |msg, meta| {
               let dp_value = msg.data.dpValues[0];
               let value = tuya::dp_value(dp_value);
               switch dp_value.dp {
                   1 => payload("smoke_state", lookup(["alarm", "normal"], value)),
                   2 => #{ smoke_value: value },
                   8 => #{ self_checking: value },
                   9 => payload("checking_result", lookup(global::CHECKING_RESULTS, value)),
                   11 => #{ smoke_test: value },
                   12 => #{ lifecycle: value },
                   15 => #{ battery: value },
                   14 => payload("battery_state", lookup(global::BATTERY_STATES, value)),
                   16 => #{ silence: value },
               }
           } },
    ],
    to_zigbee: [
        #{ key: ["self_checking", "silence"],
           convert_set: |key, value, meta| {
               switch key {
                   "self_checking" => tuya::send_dp(8, tuya::DP_BOOL, value),
                   "silence" => tuya::send_dp(16, tuya::DP_BOOL, value),
               }
           } },
    ],
});
