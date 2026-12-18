// AsteroID sensor units (asteroid.ts): what their `meta.overrideHaDiscoveryPayload` shares. The
// probe's connection status (`sensor_status`) gets the probe's name, and a measurement is
// unavailable in Home Assistant while the probe reports an error.

// `const tpl = payload.value_template ?? payload.val_tpl ?? ""`
fn template(payload) {
    payload.value_template ?? payload.val_tpl ?? ""
}

// `if (tpl.includes("sensor_status")) payload.name = probe`
fn probe_name(payload, probe) {
    if template(payload).contains("sensor_status") {
        payload.name = probe;
    }
    payload
}

// A measurement of `classes` also needs `sensor_status` to be "OK" to be available.
fn probe_availability(payload, classes) {
    let cls = payload.device_class ?? payload.dev_cla;
    if !classes.contains(cls) {
        return payload;
    }
    let topic = payload.state_topic ?? payload.stat_t;
    if topic == () || topic == "" {
        return payload;
    }
    let status = #{
        topic: topic,
        value_template: "{{ 'online' if value_json.sensor_status | default('ERROR') == 'OK' else 'offline' }}",
        payload_available: "online",
        payload_not_available: "offline",
    };
    if type_of(payload.availability) == "array" {
        payload.availability.push(status);
    } else {
        payload.availability = [status];
    }
    payload.availability_mode = "all";
    payload
}

fn is_word_char(c) {
    (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_'
}

// `/\b<word>\b/.test(s)` for a word of word characters
fn has_word(s, word) {
    let at = s.index_of(word);
    while at >= 0 {
        let end = at + word.len();
        let before = at == 0 || !is_word_char(s[at - 1]);
        let after = end >= s.len() || !is_word_char(s[end]);
        if before && after {
            return true;
        }
        at = s.index_of(word, at + 1);
    }
    false
}

// `/(?:^|_)<word>$/.test(s)`
fn ends_with_word(s, word) {
    s == word || s.ends_with("_" + word)
}
