// Shelly SBTR-001AEU — Thermostatic radiator valve (BLU TRV)
// Port of the zigbee-herdsman-converters definition (src/devices/shelly.ts) and its local
// helpers (`shellyTRV*`).
//
// The valve sleeps, so herdsman keeps what it is asked to do per device and delivers it when the
// valve wakes (a report of the battery, the manual mode cluster or the thermostat, a device
// announce):
//
// * Thermostat settings (setpoints, system mode, calibration, setpoint limits): queued, written
//   with retries every 5 s (at most 30 attempts within an hour) and confirmed only by a report
//   or read of the value written; a different value queues the write again.
// * External temperature and occupancy: sent as the reports of a bound sensor
//   (msTemperatureMeasurement / msOccupancySensing, `zcl::send_report`), after enabling the
//   source's bit of `remoteSensing`; retried and confirmed from the thermostat's feedback.
//
// herdsman keeps the queues in `device.meta` (database.db); here they are in the converters'
// store, which a restart forgets: a request still waiting for the valve is dropped then.
// herdsman's work in flight (one setpoint writer, one temperature read per device) is guarded
// by a time stamp in the store, so a chain that never finished doesn't block the next one.
// herdsman starts the deliveries of one message in parallel; here a message's responders run
// them one after another.

const MANUFACTURER_CODE = 0x1490;
// SHELLY_TRV_CONFIRMATION_MS: how long a sent value may be confirmed
const CONFIRMATION_MS = 5400000;
// SHELLY_TRV_RETRY_MS: between two writes / feedback reads of one request
const RETRY_MS = 5000;
const MAX_FEEDBACK_READS = 30;
const TEMPERATURE_FEEDBACK_WINDOW_MS = 10000;
// SHELLY_TRV_EXTERNAL_*_MIN_RETRY_INTERVAL_MS, _MAX_ATTEMPTS, _MAX_AGE_MS
const INPUT_MIN_RETRY_INTERVAL_MS = 1500;
const INPUT_MAX_ATTEMPTS = 30;
const INPUT_MAX_AGE_MS = 3600000;
const SETTING_MAX_ATTEMPTS = 30;
const SETTING_MAX_AGE_MS = 3600000;
// how long work in flight blocks another start (herdsman: until its promise settles)
const RUNNING_MS = 60000;

// ---- shared ----------------------------------------------------------------------------------

// shellyTRVReadFeedback: a bounded best-effort read; a sleeping TRV must not turn successful
// sending into an error
fn read_feedback(attributes) {
    zcl::optional(zcl::read("hvacThermostat", attributes, #{ timeout: 3000, send_policy: "immediate" }))
}

// ids of requests (herdsman: `${Date.now()}-${++sequence}`)
fn next_id() {
    let n = store_get("shellyTRV", "sequence", 0) + 1;
    store_put("shellyTRV", "sequence", n);
    `${date_now()}-${n}`
}

fn is_running(meta, key) {
    let since = store_get(meta, key);
    since != () && date_now() - since < global::RUNNING_MS
}

fn shelly_can_read_feedback(record, deadline) {
    let reads = record.feedback_reads ?? 0;
    date_now() < deadline && reads < global::MAX_FEEDBACK_READS
        && !(reads > 0 && date_now() - record.last_feedback_at < global::RETRY_MS)
}

// shellyTRVRemoteSensingFromState: the RemoteSensing bit mask from the cached state
fn remote_sensing_from_state(state) {
    if is_number(state.remote_sensing_raw) {
        return state.remote_sensing_raw;
    }
    let remote = state.remote_sensing;
    if type_of(remote) != "map" {
        return 0;
    }
    let value = 0;
    if remote.local_temperature == "remotely" { value = value | 1; }
    if remote.outdoor_temperature == "remotely" { value = value | 2; }
    if remote.occupancy == "remotely" { value = value | 4; }
    value
}

// shellyTRVGetRemoteSensing: the reported value, else the cached attribute, else the state
fn remote_sensing(cached, state, reported) {
    if reported != () {
        return reported;
    }
    if is_number(cached) {
        return cached;
    }
    remote_sensing_from_state(state)
}

// shellyTRVRequiredRemoteSensing: every source bit a pending request needs, so concurrent
// temperature and occupancy retries don't clear each other's bit
fn required_remote_sensing(meta, remote) {
    let required = remote;
    if store_get(meta, "temperature_request") != () { required = required | 1; }
    if store_get(meta, "occupancy_request") != () { required = required | 4; }
    required
}

// shellyTRVEnableRemoteTemperature / Occupancy: the write enabling `bit`, when it is needed
fn enable_remote(meta, remote, bit) {
    let enabled = required_remote_sensing(meta, remote) | bit;
    if enabled == remote {
        return [];
    }
    [zcl::write("hvacThermostat", [["remoteSensing", enabled]],
        #{ disable_response: true, disable_default_response: true })]
}

// endpoint.report(cluster, {attribute: value}, {direction: SERVER_TO_CLIENT, srcEndpoint: 1, ..})
fn report_as_sensor(cluster, attribute, value) {
    zcl::send_report(cluster, [[attribute, value]], #{ direction: "server_to_client",
        src_endpoint: 1, disable_response: true, disable_default_response: true })
}

// ---- external input status (shellyTRVUpdateInputStatus / shellyTRVInputStatus) --------------

fn input_record(meta, kind) {
    store_get(meta, "inputs", #{})[kind]
}

fn put_input_record(meta, kind, record) {
    let root = store_get(meta, "inputs", #{});
    root[kind] = record;
    store_put(meta, "inputs", root);
}

// the request with its id (a temperature request gets one here)
fn update_input_status(meta, kind, status, request) {
    let record = input_record(meta, kind) ?? #{};
    record.requested = if kind == "temperature" { request.temperature } else { request.occupancy };
    record.created_at = request.created_at;
    record.status = status;
    if kind == "temperature" {
        if request.request_id == () {
            request.request_id = next_id();
        }
        record.request_id = request.request_id;
        if status == "pending" {
            record.delivery_status = "pending";
            record.remove("attempt_started_at");
            record.remove("feedback");
            record.remove("confirmation_expires_at");
            record.remove("last_feedback_at");
            record.feedback_reads = 0;
        }
    }
    put_input_record(meta, kind, record);
    request
}

// `{external_temperature}` / `{external_occupancy}`: the last request; adopts a pending request
// the record doesn't know and expires old ones
fn input_status(meta, kind) {
    let pending_key = kind + "_request";
    let value_key = if kind == "temperature" { "temperature" } else { "occupancy" };
    let pending = store_get(meta, pending_key);
    let record = input_record(meta, kind);
    if pending != () && (record == () || record.created_at != pending.created_at
            || record.requested != pending[value_key]
            || (kind == "temperature" && (pending.request_id == () || pending.request_id != record.request_id))) {
        pending = update_input_status(meta, kind, "pending", pending);
        store_put(meta, pending_key, pending);
        record = input_record(meta, kind);
    }
    if pending != () && kind == "temperature" {
        expire_temperature_request(meta, pending);
        record = input_record(meta, kind);
    }
    if pending != () && kind != "temperature" && date_now() - pending.created_at >= 3600000 {
        update_input_status(meta, kind, "expired", pending);
        store_clear(meta, pending_key);
        record = input_record(meta, kind);
    }
    let result = #{};
    if record != () && record.requested != () {
        result["external_" + kind] = record.requested;
    }
    result
}

fn all_input_status(meta) {
    let status = input_status(meta, "temperature");
    status += input_status(meta, "occupancy");
    status
}

// shellyTRVInputRequests(key).reserve: counts an attempt
fn reserve(meta, key, request) {
    request.last_attempt_at = date_now();
    request.attempts += 1;
    store_put(meta, key, request);
    request
}

// ---- external temperature --------------------------------------------------------------------

fn current_temperature_record(meta, request) {
    let record = input_record(meta, "temperature");
    let pending = store_get(meta, "temperature_request");
    if pending != () && pending.request_id == request.request_id
            && record != () && record.request_id == request.request_id {
        record
    } else {
        ()
    }
}

fn temperature_deadline(request, record) {
    record.confirmation_expires_at
        ?? ((record.attempt_started_at ?? request.last_attempt_at ?? request.created_at) + global::CONFIRMATION_MS)
}

// shellyTRVTryTemperatureConfirmation: fresh localTemp and remoteSensing that agree with it
fn try_temperature_confirmation(meta, request) {
    let record = current_temperature_record(meta, request);
    if record == () || record.delivery_status != "sent"
            || date_now() >= temperature_deadline(request, record) {
        return false;
    }
    let feedback = record.feedback;
    if feedback == () || !is_number(feedback.local_temp_at) || !is_number(feedback.remote_sensing_at) {
        return false;
    }
    let oldest = if feedback.local_temp_at < feedback.remote_sensing_at { feedback.local_temp_at } else { feedback.remote_sensing_at };
    let newest = if feedback.local_temp_at > feedback.remote_sensing_at { feedback.local_temp_at } else { feedback.remote_sensing_at };
    if oldest < record.attempt_started_at
            || newest - oldest > global::TEMPERATURE_FEEDBACK_WINDOW_MS
            || date_now() - oldest > global::TEMPERATURE_FEEDBACK_WINDOW_MS {
        return false;
    }
    // an observation of agreement, not an echo of the external-temperature register
    if feedback.local_temp != request.measured_value || (feedback.remote_sensing & 1) == 0 {
        return false;
    }
    update_input_status(meta, "temperature", "confirmed", request);
    store_clear(meta, "temperature_request");
    log_debug(`External temperature ${js_string(request.temperature)} °C matches fresh thermostat feedback from '${meta.device.ieee_address}'`);
    true
}

fn observe_temperature_feedback(meta, request, data) {
    let record = current_temperature_record(meta, request);
    if record == () || !is_number(record.attempt_started_at) {
        return;
    }
    let feedback = record.feedback ?? #{};
    let now = date_now();
    let local = data.localTemp;
    if is_integer(local) && local >= -27315 && local <= 32767 {
        feedback.local_temp = local;
        feedback.local_temp_at = now;
    }
    if is_integer(data.remoteSensing) {
        feedback.remote_sensing = data.remoteSensing;
        feedback.remote_sensing_at = now;
    }
    record.feedback = feedback;
    put_input_record(meta, "temperature", record);
    try_temperature_confirmation(meta, request);
}

// shellyTRVExpireTemperatureRequest: once sent, wait for observations until the age limit
fn expire_temperature_request(meta, request) {
    let record = current_temperature_record(meta, request);
    let expired = if record != () && record.delivery_status == "sent" {
        date_now() >= temperature_deadline(request, record)
    } else {
        date_now() - request.created_at >= global::INPUT_MAX_AGE_MS
            || request.attempts >= global::INPUT_MAX_ATTEMPTS
    };
    if !expired {
        return false;
    }
    update_input_status(meta, "temperature", "expired", request);
    store_clear(meta, "temperature_request");
    true
}

// shellyTRVReadTemperatureFeedback: one tracked read of remoteSensing and localTemp at a time
fn read_temperature_feedback(meta, request) {
    let record = current_temperature_record(meta, request);
    if record == () || record.delivery_status != "sent"
            || !shelly_can_read_feedback(record, temperature_deadline(request, record))
            || is_running(meta, "temperature_read_running") {
        return [];
    }
    store_put(meta, "temperature_read_running", date_now());
    record.feedback_reads = (record.feedback_reads ?? 0) + 1;
    record.last_feedback_at = date_now();
    put_input_record(meta, "temperature", record);
    [
        read_feedback(["remoteSensing", "localTemp"]),
        zcl::computed(|meta| { store_clear(meta, "temperature_read_running"); [] }),
    ]
}

// shellyTRVDeliverExternalTemperature; a failure before the report was sent marks it failed
fn deliver_temperature(meta, request, remote) {
    if current_temperature_record(meta, request) == () {
        return [];
    }
    let steps = enable_remote(meta, remote, 1);
    steps.push(zcl::computed(|meta| send_temperature(meta, request)));
    [zcl::attempt(steps, [zcl::computed(|meta| temperature_failed(meta, request))])]
}

fn send_temperature(meta, request) {
    let record = current_temperature_record(meta, request);
    if record == () || record.delivery_status == "sent" {
        return [];
    }
    record.attempt_started_at = date_now();
    record.feedback = #{};
    put_input_record(meta, "temperature", record);
    [
        report_as_sensor("msTemperatureMeasurement", "measuredValue", request.measured_value),
        zcl::computed(|meta| temperature_sent(meta, request)),
    ]
}

fn temperature_sent(meta, request) {
    // an older send must not overwrite a newer request
    let record = current_temperature_record(meta, request);
    if record == () {
        return [];
    }
    record.delivery_status = "sent";
    record.status = "sent";
    record.confirmation_expires_at = date_now() + global::CONFIRMATION_MS;
    put_input_record(meta, "temperature", record);
    try_temperature_confirmation(meta, request);
    read_temperature_feedback(meta, request)
}

fn temperature_failed(meta, request) {
    let record = current_temperature_record(meta, request);
    if record != () && record.delivery_status != "sent" {
        record.delivery_status = "failed";
        record.feedback = #{};
        put_input_record(meta, "temperature", record);
    }
    log_debug(`External temperature delivery to '${meta.device.ieee_address}' failed`);
    []
}

// tzShellyTRVExternalTemperature: stores the request and sends it right away
fn tz_external_temperature() {
    #{
        key: ["external_temperature"],
        convert_set: |key, value, meta| {
            assert_number(value, key);
            if value < -40 || value > 85 {
                throw `External temperature must be between -40 and 85 °C, got ${js_string(value)}`;
            }
            let temperature = math_round(value * 100.0) / 100.0;
            let request = #{ temperature: temperature, measured_value: math_round(temperature * 100.0),
                created_at: date_now(), last_attempt_at: 0, attempts: 0 };
            store_put(meta, "temperature_request", request);
            request = update_input_status(meta, "temperature", "pending", request);
            store_put(meta, "temperature_request", request);
            let status = input_status(meta, "temperature");
            let cached = cluster_attribute_value(meta, "hvacThermostat", "remoteSensing");
            let remote = remote_sensing(cached, meta.state, ());
            let reserved = reserve(meta, "temperature_request", request);
            let actions = [zcl::publish_state(status)];
            actions += deliver_temperature(meta, reserved, remote);
            #{ actions: actions, state: status }
        },
    }
}

// fzShellyTRVExternalTemperature: observes the feedback, retries while the valve is awake
fn external_temperature_feedback(msg, meta) {
    if store_get(meta, "temperature_request") == () {
        return [];
    }
    input_status(meta, "temperature");
    let request = store_get(meta, "temperature_request");
    if request == () || expire_temperature_request(meta, request) {
        return [];
    }
    observe_temperature_feedback(meta, request, msg.data);
    let record = current_temperature_record(meta, request);
    if record == () || msg.type != "attributeReport" {
        return [];
    }
    if record.delivery_status == "sent" {
        return read_temperature_feedback(meta, request);
    }
    if date_now() - request.last_attempt_at < global::INPUT_MIN_RETRY_INTERVAL_MS {
        return [];
    }
    let cached = cluster_attribute_value(msg, "hvacThermostat", "remoteSensing");
    let remote = remote_sensing(cached, meta.state, msg.data.remoteSensing);
    deliver_temperature(meta, reserve(meta, "temperature_request", request), remote)
}

// shellyTRVExternalTemperatureOnEvent (deviceAnnounce)
fn external_temperature_announce(meta, cached) {
    input_status(meta, "temperature");
    let request = store_get(meta, "temperature_request");
    if request == () || expire_temperature_request(meta, request) {
        return [];
    }
    let record = current_temperature_record(meta, request);
    if record != () && record.delivery_status == "sent" {
        return read_temperature_feedback(meta, request);
    }
    if date_now() - request.last_attempt_at < global::INPUT_MIN_RETRY_INTERVAL_MS {
        return [];
    }
    let reserved = reserve(meta, "temperature_request", request);
    deliver_temperature(meta, reserved, remote_sensing(cached, meta.state, ()))
}

// ---- external occupancy ----------------------------------------------------------------------

// shellyTRVDeliverExternalOccupancy; failures are only logged
fn deliver_occupancy(meta, request, remote) {
    let steps = enable_remote(meta, remote, 4);
    steps.push(report_as_sensor("msOccupancySensing", "occupancy", if request.occupancy { 1 } else { 0 }));
    steps.push(read_feedback(["remoteSensing", "occupancy"]));
    [zcl::attempt(steps)]
}

fn occupancy_is_confirmed(request, occupancy, remote) {
    occupancy != () && ((occupancy & 1) != 0) == request.occupancy && (remote & 4) != 0
}

fn occupancy_is_expired(request) {
    request.attempts >= global::INPUT_MAX_ATTEMPTS
        || date_now() - request.created_at >= global::INPUT_MAX_AGE_MS
}

fn expire_occupancy(meta, request) {
    update_input_status(meta, "occupancy", "expired", request);
    store_clear(meta, "occupancy_request");
    log_warning(`External occupancy ${request.occupancy} was not confirmed by '${meta.device.ieee_address}'`);
}

// tzShellyTRVExternalOccupancy: stores the request and sends it right away
fn tz_external_occupancy() {
    #{
        key: ["external_occupancy"],
        convert_set: |key, value, meta| {
            if type_of(value) != "bool" {
                throw `External occupancy must be true or false, got ${value}`;
            }
            let request = #{ occupancy: value, created_at: date_now(), last_attempt_at: 0, attempts: 0 };
            store_put(meta, "occupancy_request", request);
            update_input_status(meta, "occupancy", "pending", request);
            let status = input_status(meta, "occupancy");
            let cached = cluster_attribute_value(meta, "hvacThermostat", "remoteSensing");
            let remote = remote_sensing(cached, meta.state, ());
            let reserved = reserve(meta, "occupancy_request", request);
            let actions = [zcl::publish_state(status)];
            actions += deliver_occupancy(meta, reserved, remote);
            #{ actions: actions, state: status }
        },
    }
}

// fzShellyTRVExternalOccupancy: confirms from the thermostat's reports, retries while awake
fn external_occupancy_feedback(msg, meta) {
    let request = store_get(meta, "occupancy_request");
    if request == () {
        return [];
    }
    let reported = if is_number(msg.data.remoteSensing) { msg.data.remoteSensing } else { () };
    let cached = cluster_attribute_value(msg, "hvacThermostat", "remoteSensing");
    let remote = remote_sensing(cached, meta.state, reported);
    if occupancy_is_confirmed(request, msg.data.occupancy, remote) {
        update_input_status(meta, "occupancy", "confirmed", request);
        store_clear(meta, "occupancy_request");
        log_debug(`External occupancy ${request.occupancy} was confirmed by '${meta.device.ieee_address}'`);
        return [];
    }
    if occupancy_is_expired(request) {
        expire_occupancy(meta, request);
        return [];
    }
    if msg.type != "attributeReport"
            || date_now() - request.last_attempt_at < global::INPUT_MIN_RETRY_INTERVAL_MS {
        return [];
    }
    deliver_occupancy(meta, reserve(meta, "occupancy_request", request), remote)
}

// shellyTRVExternalOccupancyOnEvent (deviceAnnounce)
fn external_occupancy_announce(meta, cached) {
    let request = store_get(meta, "occupancy_request");
    if request == () {
        return [];
    }
    if occupancy_is_expired(request) {
        expire_occupancy(meta, request);
        return [];
    }
    if date_now() - request.last_attempt_at < global::INPUT_MIN_RETRY_INTERVAL_MS {
        return [];
    }
    let remote = remote_sensing(cached, meta.state, ());
    deliver_occupancy(meta, reserve(meta, "occupancy_request", request), remote)
}

// ---- thermostat settings ---------------------------------------------------------------------

// setpointAttributes
fn setting_attribute(key) {
    switch key {
        "occupied_heating_setpoint" => "occupiedHeatingSetpoint",
        "unoccupied_heating_setpoint" => "unoccupiedHeatingSetpoint",
        "system_mode" => "systemMode",
        "local_temperature_calibration" => "localTemperatureCalibration",
        "min_heat_setpoint_limit" => "minHeatSetpointLimit",
        "max_heat_setpoint_limit" => "maxHeatSetpointLimit",
        _ => (),
    }
}

fn setting_keys() {
    ["occupied_heating_setpoint", "unoccupied_heating_setpoint", "system_mode",
     "local_temperature_calibration", "min_heat_setpoint_limit", "max_heat_setpoint_limit"]
}

fn put_setting(meta, key, record) {
    let root = store_get(meta, "settings", #{});
    root[key] = record;
    store_put(meta, "settings", root);
    // herdsman's records keep the order they were first set in
    let order = store_get(meta, "setting_order", []);
    if !order.contains(key) {
        order.push(key);
        store_put(meta, "setting_order", order);
    }
}

// the record of `key` while it is still request `id`
fn current_setting(meta, key, id) {
    let record = store_get(meta, "settings", #{})[key];
    if record != () && record.id == id { record } else { () }
}

fn delivery_deadline(record) {
    record.created_at + global::SETTING_MAX_AGE_MS
}

fn confirmation_deadline(record) {
    if record.attempts > 0 {
        record.last_attempt_at + global::CONFIRMATION_MS
    } else {
        record.created_at + global::SETTING_MAX_AGE_MS
    }
}

fn can_write_setting(record) {
    date_now() < delivery_deadline(record) && record.attempts < global::SETTING_MAX_ATTEMPTS
}

fn should_write_setting(record) {
    can_write_setting(record)
        && (record.write_required ?? (record.delivery_status != "sent"))
        && (record.attempts == 0 || date_now() - record.last_attempt_at >= global::RETRY_MS)
}

fn setting_active(record) {
    record != () && ["pending", "sent", "awaiting_confirmation"].contains(record.status)
}

// shellyTRVRefreshSettings
fn refresh_settings(meta) {
    let root = store_get(meta, "settings", #{});
    let changed = false;
    for key in setting_keys() {
        let record = root[key];
        if setting_active(record) {
            let next = if date_now() >= confirmation_deadline(record) {
                "expired"
            } else if record.delivery_status == "sent" && record.write_required != true {
                "sent"
            } else if can_write_setting(record) {
                "pending"
            } else {
                "awaiting_confirmation"
            };
            if record.status != next {
                record.status = next;
                root[key] = record;
                changed = true;
            }
        }
    }
    if changed {
        store_put(meta, "settings", root);
    }
}

// shellyTRVReadSettingFeedback through shellyTRVReadTrackedFeedback
fn read_setting_feedback(meta, key, id) {
    let record = current_setting(meta, key, id);
    if !setting_active(record) || !shelly_can_read_feedback(record, confirmation_deadline(record)) {
        return [];
    }
    record.feedback_reads = (record.feedback_reads ?? 0) + 1;
    record.last_feedback_at = date_now();
    put_setting(meta, key, record);
    [read_feedback([setting_attribute(key)])]
}

// shellyTRVDeliverSetpoints: one writer per device, which takes the queued settings in turn
fn deliver_setpoints(meta) {
    if is_running(meta, "setpoints_running") {
        return [];
    }
    store_put(meta, "setpoints_running", date_now());
    [zcl::computed(|meta| setpoints_step(meta, []))]
}

fn setpoints_step(meta, attempted) {
    store_put(meta, "setpoints_running", date_now());
    refresh_settings(meta);
    let root = store_get(meta, "settings", #{});
    let key = ();
    for k in store_get(meta, "setting_order", []) {
        let r = root[k];
        if setting_active(r) && !attempted.contains(r.id) && (should_write_setting(r)
                || (r.attempts > 0 && shelly_can_read_feedback(r, confirmation_deadline(r)))) {
            key = k;
            break;
        }
    }
    if key == () {
        store_clear(meta, "setpoints_running");
        refresh_settings(meta);
        return [];
    }
    let record = root[key];
    let id = record.id;
    attempted.push(id);
    let next_step = zcl::computed(|meta| setpoints_step(meta, attempted));
    if !should_write_setting(record) {
        let steps = read_setting_feedback(meta, key, id);
        steps.push(next_step);
        return steps;
    }
    record.remove("mismatch_at");
    record.attempts += 1;
    record.last_attempt_at = date_now();
    put_setting(meta, key, record);
    // no second, hidden queue replaying obsolete values after a newer request
    let write = zcl::write("hvacThermostat", [[setting_attribute(key), record.raw]],
        #{ timeout: 3000, send_policy: "immediate", disable_recovery: true });
    [
        zcl::attempt([write, zcl::computed(|meta| setting_written(meta, key, id))],
            [zcl::computed(|meta| setting_failed(meta, key, id))]),
        // a missing write response doesn't prove the write wasn't applied: read it back
        zcl::computed(|meta| {
            let r = current_setting(meta, key, id);
            if r != () && r.status != "confirmed" { read_setting_feedback(meta, key, id) } else { [] }
        }),
        next_step,
    ]
}

fn setting_written(meta, key, id) {
    let record = current_setting(meta, key, id);
    if record == () || record.status == "expired" {
        return [];
    }
    record.delivery_status = "sent";
    if record.status != "confirmed" {
        record.write_required = record.mismatch_at != () && record.mismatch_at >= record.last_attempt_at;
        record.status = "sent";
    }
    put_setting(meta, key, record);
    []
}

fn setting_failed(meta, key, id) {
    let record = current_setting(meta, key, id);
    if record == () || record.status == "expired" {
        return [];
    }
    record.delivery_status = "failed";
    record.write_required = true;
    put_setting(meta, key, record);
    log_debug(`Thermostat setting ${key}=${record.requested} for '${meta.device.ieee_address}' remains queued`);
    []
}

// utils.normalizeCelsiusVersionOfFahrenheit
fn normalize_fahrenheit(celsius) {
    let fahrenheit = celsius * 1.8 + 32.0;
    let rounded = to_fixed(math_round(js_number(to_fixed(fahrenheit * 2.0, 1))) / 2.0, 1);
    js_number(to_fixed((js_number(rounded) - 32.0) / 1.8, 2))
}

// shellyTRVNormalizeSetting: the value requested (°C) and the attribute's raw value
fn normalize_setting(key, value, options) {
    if key == "system_mode" {
        let modes = #{ off: 0, auto: 1, heat: 4 };
        if type_of(value) != "string" || !modes.contains(value) {
            throw "system_mode must be off, auto or heat";
        }
        return #{ requested: value, raw: modes[value] };
    }
    assert_number(value, key);
    let calibration = key == "local_temperature_calibration";
    let lo = if calibration { -10 } else { 4 };
    let hi = if calibration { 10 } else { 30 };
    if value < lo || value > hi {
        throw `${key} must be between ${lo} and ${hi} degrees Celsius`;
    }
    // API values are Celsius; calibration is a Celsius difference
    let celsius = if !calibration && options.thermostat_unit == "fahrenheit" {
        normalize_fahrenheit(value)
    } else {
        value
    };
    // utils.precisionRound(celsius, 1): Math.round, halves up (`precision_round` rounds them
    // away from zero)
    let requested = math_round(celsius * 10.0) / 10.0;
    if requested < lo { requested = lo; }
    if requested > hi { requested = hi; }
    #{ requested: requested, raw: math_round(requested * (if calibration { 10 } else { 100 })) }
}

// tzShellyTRVSettingWriters: one converter per writable property
fn tz_setting(name) {
    #{
        key: [name],
        options: [e::enum_("thermostat_unit", access::SET, ["celsius", "fahrenheit"])
            .with_description("Controls the temperature unit of the thermostat (default celsius).")],
        convert_set: |key, value, meta| {
            let setting = normalize_setting(key, value, meta.options);
            put_setting(meta, key, #{
                id: next_id(), requested: setting.requested, raw: setting.raw,
                created_at: date_now(), attempts: 0, last_attempt_at: 0, feedback_reads: 0,
                last_feedback_at: 0, write_required: true, status: "pending",
                delivery_status: "pending",
            });
            // the last reported value stays until a fresh device attribute arrives
            #{ actions: deliver_setpoints(meta), state: #{} }
        },
        convert_get: |key, meta| [zcl::read("hvacThermostat", [setting_attribute(key)],
            #{ timeout: 3000, send_policy: "immediate" })],
    }
}

// fzShellyTRVSetpoints: only a value present in this report / response confirms a request
fn setpoints_feedback(msg, meta) {
    let root = store_get(meta, "settings", #{});
    for key in setting_keys() {
        let record = root[key];
        if !setting_active(record) || record.attempts == 0 || date_now() >= confirmation_deadline(record) {
            continue;
        }
        let value = msg.data[setting_attribute(key)];
        if value == record.raw {
            record.status = "confirmed";
            record.write_required = false;
        } else if value != () {
            // a fresh mismatch permits another write within the delivery budget
            record.write_required = true;
            record.mismatch_at = date_now();
        }
        root[key] = record;
    }
    store_put(meta, "settings", root);
    refresh_settings(meta);
    if msg.type == "attributeReport" { deliver_setpoints(meta) } else { [] }
}

// fzShellyTRVWake: any report shows the valve awake
fn wake(meta) {
    refresh_settings(meta);
    let actions = deliver_setpoints(meta);
    input_status(meta, "temperature");
    let request = store_get(meta, "temperature_request");
    if request != () {
        actions += read_temperature_feedback(meta, request);
    }
    actions
}

fn on_announce(meta) {
    let cached = cluster_attribute_value(1, "hvacThermostat", "remoteSensing");
    let actions = external_temperature_announce(meta, cached);
    actions += external_occupancy_announce(meta, cached);
    actions += deliver_setpoints(meta);
    actions
}

device(#{
    zigbee_model: ["BLU TRV"],
    model: "SBTR-001AEU",
    vendor: "Shelly",
    description: "Thermostatic radiator valve",

    from_zigbee: [
        #{
            cluster: "hvacThermostat",
            types: ["attributeReport", "readResponse"],
            convert: |msg, meta| all_input_status(meta),
        },
        #{
            cluster: "hvacThermostat",
            types: ["attributeReport", "readResponse"],
            convert: |msg, meta| {
                if msg.data.alarmMask == () {
                    return ();
                }
                #{ calibration_ok: (msg.data.alarmMask & 4) == 0 }
            },
        },
    ],

    responders: [
        #{ cluster: "hvacThermostat", types: ["attributeReport", "readResponse"],
           respond: |msg, meta| setpoints_feedback(msg, meta) },
        #{ cluster: "genPowerCfg", types: ["attributeReport"], respond: |msg, meta| wake(meta) },
        #{ cluster: "shellyTRVManualMode", types: ["attributeReport"], respond: |msg, meta| wake(meta) },
        #{ cluster: "hvacThermostat", types: ["attributeReport", "readResponse"],
           respond: |msg, meta| external_temperature_feedback(msg, meta) },
        #{ cluster: "hvacThermostat", types: ["attributeReport", "readResponse"],
           respond: |msg, meta| external_occupancy_feedback(msg, meta) },
    ],

    to_zigbee: [
        tz_setting("occupied_heating_setpoint"),
        tz_setting("unoccupied_heating_setpoint"),
        tz_setting("system_mode"),
        tz_setting("local_temperature_calibration"),
        tz_setting("min_heat_setpoint_limit"),
        tz_setting("max_heat_setpoint_limit"),
        tz_external_temperature(),
        tz_external_occupancy(),
        #{
            key: ["calibrate"],
            convert_set: |key, value, meta| [
                zcl::command("shellyTRVManualMode", "calibrate", #{}, #{ manufacturer_code: global::MANUFACTURER_CODE }),
                read_feedback(["alarmMask"]),
            ],
        },
        // shellyTRVThermostat drops the extend's writers of the settings above
        tz::thermostat_local_temperature(),
        tz::thermostat_pi_heating_demand(),
    ],

    exposes: [
        e::binary("calibration_ok", access::STATE, true, false).with_description("Calibration OK").with_category("diagnostic"),
        e::enum_("calibrate", access::SET, ["trigger"]).with_description("Trigger valve calibration").with_category("config"),
        e::numeric("external_temperature", access::STATE_SET)
            .with_unit("°C")
            .with_value_min(-40)
            .with_value_max(85)
            .with_value_step(0.01)
            .with_description("External room temperature used by the thermostat"),
        e::binary("external_occupancy", access::STATE_SET, true, false)
            .with_description("External occupancy state used to select the occupied or unoccupied heating setpoint"),
    ],

    extend: [
        battery(),
        without_to_zigbee(thermostat(#{
            local_temperature_calibration: #{ values: #{ min: -10, max: 10, step: 0.1 } },
            setpoints: #{
                to_zigbee: #{ skip: true },
                values: #{
                    occupiedHeatingSetpoint: #{ min: 4, max: 30, step: 0.1 },
                    unoccupiedHeatingSetpoint: #{ min: 4, max: 30, step: 0.1 },
                },
            },
            setpoints_limit: [
                ["minHeatSetpointLimit", #{ min: 4, max: 30, step: 0.1 }],
                ["maxHeatSetpointLimit", #{ min: 4, max: 30, step: 0.1 }],
            ],
            system_mode: #{ values: ["off", "auto", "heat"] },
            pi_heating_demand: #{ values: true, dont_map_pi_heating_demand: true },
        })),
        custom_cluster("shellyTRVManualMode", 0xfc24, #{
            manualMode: #{ id: 0x0000, type: "uint8" },
            position: #{ id: 0x0001, type: "uint8" },
        }, #{
            manufacturer_code: global::MANUFACTURER_CODE,
            commands: #{ calibrate: #{ id: 0x00, parameters: [] } },
        }),
        binary(#{
            name: "manual_mode",
            cluster: "shellyTRVManualMode",
            attribute: #{ id: 0x0000, type: "uint8" },
            value_on: [true, 1],
            value_off: [false, 0],
            reporting: #{ min: "MIN", max: "1_HOUR", change: 1 },
            description: "Manual mode (0 = auto, 1 = manual)",
            access: "ALL",
        }),
        numeric(#{
            name: "valve_position",
            cluster: "shellyTRVManualMode",
            attribute: #{ id: 0x0001, type: "uint8" },
            value_min: 0,
            value_max: 100,
            reporting: #{ min: "10_SECONDS", max: "1_HOUR", change: 1 },
            description: "Valve position (0-100%)",
            unit: "%",
            access: "ALL",
        }),
        identify(),
    ],

    configure: [
        zcl::bind("hvacThermostat", #{ endpoint: 1 }),
        zcl::report("hvacThermostat", "remoteSensing", 0, 3600, 0, #{ endpoint: 1 }),
        zcl::report("hvacThermostat", "alarmMask", 0, 3600, 0, #{ endpoint: 1 }),
        // occupancy is readable, not reportable
        read_feedback(["remoteSensing", "occupancy", "alarmMask"]),
    ],

    on_event: [#{ events: ["deviceAnnounce"], actions: |event, meta| on_announce(meta) }],
});
