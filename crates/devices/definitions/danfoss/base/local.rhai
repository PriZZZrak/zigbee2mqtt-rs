// Converters and steps of herdsman's src/devices/danfoss.ts shared by its definitions

const DANFOSS = #{ manufacturer_code: 0x1246 };

// setTime: the time, its zone and its daylight saving, as a synchronized clock (timeStatus bit 1)
fn set_time(options) {
    zcl::computed(|meta| {
        let t = time_cluster_attributes();
        zcl::write("genTime", [
            ["time", t.time], ["timeStatus", 2], ["timeZone", t.timeZone],
            ["dstStart", t.dstStart], ["dstEnd", t.dstEnd], ["dstShift", t.dstShift],
        ], options)
    })
}

// A `/get` of a manufacturer specific attribute
fn tz_read(key, cluster, attribute) {
    #{ key: [key], convert_get: |key, meta| [zcl::read(cluster, [attribute], global::DANFOSS)] }
}

// --- the floor heating controllers Icon and Icon2 ---

// fzLocal.danfoss_icon_battery
fn fz_icon_battery() {
    #{ cluster: "genPowerCfg", types: ["attributeReport", "readResponse"],
       convert: |msg, meta| {
           let v = msg.data.batteryPercentageRemaining;
           let result = #{};
           if v != () { result[postfix_with_endpoint_name("battery", msg, meta)] = precision_round(v / 2.0, 2); }
           result
       } }
}

// Enum attributes `[attribute, property, names by value]`; a value without a name as it is
fn fz_enums(cluster, enums) {
    #{ cluster: cluster, types: ["attributeReport", "readResponse"],
       convert: |msg, meta| {
           let result = #{};
           for e in enums {
               let v = msg.data[e[0]];
               if v != () { result[postfix_with_endpoint_name(e[1], msg, meta)] = e[2][js_string(v)] ?? v; }
           }
           result
       } }
}

// fzLocal.danfoss_thermostat
fn fz_room() {
    let status = fz_enums("hvacThermostat", [["danfossRoomStatusCode", "room_status_code",
        #{ "0": "no_error", "257": "missing_rt", "513": "rt_touch_error", "1025": "floor_sensor_short_circuit", "2049": "floor_sensor_disconnected" }]]);
    #{ cluster: "hvacThermostat", types: ["attributeReport", "readResponse"],
       convert: |msg, meta| {
           let result = status.convert.call(msg, meta);
           let output = msg.data.danfossOutputStatus;
           if output != () {
               result[postfix_with_endpoint_name("output_status", msg, meta)] = if output == 1 { "active" } else { "inactive" };
               result[postfix_with_endpoint_name("running_state", msg, meta)] = if output == 1 { "heat" } else { "idle" };
           }
           result
       } }
}

// fzLocal.danfoss_hvac_ui
fn fz_viewing_direction() {
    #{ cluster: "hvacUserInterfaceCfg", types: ["attributeReport", "readResponse"],
       convert: |msg, meta| {
           let result = #{};
           if msg.data.danfossViewingDirection != () {
               result[postfix_with_endpoint_name("viewing_direction", msg, meta)] = msg.data.danfossViewingDirection == 1;
           }
           result
       } }
}

// fzLocal.danfoss_icon_floor_sensor
fn fz_floor_sensor() {
    let disabled = #{ "0": "disable", "1": "enable" };
    let enums = fz_enums("hvacThermostat", [
        ["danfossRoomFloorSensorMode", "room_floor_sensor_mode", #{ "0": "comfort", "1": "floor_only", "2": "dual_mode" }],
        ["danfossScheduleTypeUsed", "schedule_type_used", #{ "0": "regular_schedule_selected", "1": "vacation_schedule_selected" }],
        ["danfossIcon2PreHeat", "icon2_pre_heat", disabled],
        ["danfossIcon2PreHeatStatus", "icon2_pre_heat_status", disabled],
    ]);
    #{ cluster: "hvacThermostat", types: ["attributeReport", "readResponse"],
       convert: |msg, meta| {
           let result = enums.convert.call(msg, meta);
           for limit in [["danfossFloorMinSetpoint", "floor_min_setpoint"], ["danfossFloorMaxSetpoint", "floor_max_setpoint"]] {
               let v = msg.data[limit[0]];
               if v != () {
                   let value = precision_round(v, 2) / 100.0;
                   if value >= -273.15 { result[postfix_with_endpoint_name(limit[1], msg, meta)] = value; }
               }
           }
           result
       } }
}

// fzLocal.danfoss_icon_regulator: the main controller
fn fz_regulator() {
    let applications = #{};
    for n in 0..=20 { applications[n.to_string()] = n.to_string(); }
    fz_enums("haDiagnostic", [
        ["danfossSystemStatusCode", "system_status_code", #{
            "0": "no_error", "257": "missing_expansion_board", "513": "missing_radio_module", "1025": "missing_command_module",
            "2049": "missing_master_rail", "4097": "missing_slave_rail_no_1", "8193": "missing_slave_rail_no_2",
            "16385": "pt1000_input_short_circuit", "32769": "pt1000_input_open_circuit", "258": "error_on_one_or_more_output" }],
        ["danfossHeatSupplyRequest", "heat_supply_request", #{ "0": "none", "1": "heat_supply_request" }],
        ["danfossSystemStatusWater", "system_status_water", #{ "0": "hot_water_flow_in_pipes", "1": "cool_water_flow_in_pipes" }],
        ["danfossMultimasterRole", "multimaster_role", #{ "0": "invalid_unused", "1": "master", "2": "slave_1", "3": "slave_2" }],
        ["danfossIconApplication", "icon_application", applications],
        ["danfossIconForcedHeatingCooling", "icon_forced_heating_cooling", #{ "0": "force_heating", "1": "force_cooling", "2": "none" }],
    ])
}

// tzLocal.danfoss_floor_min_setpoint / danfoss_floor_max_setpoint: in halves of a degree
fn tz_floor_setpoint(key, attribute) {
    #{ key: [key],
       convert_set: |key, value, meta| {
           assert_number(value, key);
           let halves = math_round(js_number(to_fixed(value * 2.0, 1))) / 2.0;
           let state = #{};
           state[key] = value;
           #{ actions: [zcl::write("hvacThermostat", [[attribute, js_number(to_fixed(halves, 1)) * 100.0]], global::DANFOSS)], state: state }
       },
       convert_get: |key, meta| [zcl::read("hvacThermostat", [attribute], global::DANFOSS)] }
}

// The toZigbee converters of a room both controllers have
fn tz_room() {
    [
        tz_read("room_status_code", "hvacThermostat", "danfossRoomStatusCode"),
        tz_read("output_status", "hvacThermostat", "danfossOutputStatus"),
        tz_read("room_floor_sensor_mode", "hvacThermostat", "danfossRoomFloorSensorMode"),
        tz_floor_setpoint("floor_min_setpoint", "danfossFloorMinSetpoint"),
        tz_floor_setpoint("floor_max_setpoint", "danfossFloorMaxSetpoint"),
    ]
}

// --- exposes of the controllers, on the endpoint `ep` ---

fn limit(name, min, max, ep, description) {
    e::numeric(name, access::ALL).with_value_min(min).with_value_max(max).with_value_step(0.5).with_unit("°C").with_endpoint(ep).with_description(description)
}

fn climate(ep) {
    e::climate().with_setpoint("occupied_heating_setpoint", 5, 35, 0.5, access::ALL)
        .with_local_temperature(access::STATE_GET, "Current temperature measured on the device")
        .with_system_mode(["heat"], access::ALL, "Mode of this device")
        .with_running_state(["idle", "heat"], access::STATE, "The current running state")
        .with_endpoint(ep)
}

fn room_limits(ep) {
    [
        limit("min_heat_setpoint_limit", 4, 35, ep, "Min temperature limit set on the device"),
        limit("max_heat_setpoint_limit", 4, 35, ep, "Max temperature limit set on the device"),
        e::enum_("setpoint_change_source", access::STATE, ["manual", "schedule", "externally"]).with_endpoint(ep),
        e::enum_("output_status", access::STATE_GET, ["inactive", "active"]).with_endpoint(ep).with_description("Actuator status"),
        e::enum_("room_status_code", access::STATE_GET, ["no_error", "missing_rt", "rt_touch_error", "floor_sensor_short_circuit", "floor_sensor_disconnected"]).with_endpoint(ep).with_description("Thermostat status"),
        e::enum_("room_floor_sensor_mode", access::STATE_GET, ["comfort", "floor_only", "dual_mode"]).with_endpoint(ep).with_description("Floor sensor mode"),
        limit("floor_min_setpoint", 18, 35, ep, "Min floor temperature"),
        limit("floor_max_setpoint", 18, 35, ep, "Max floor temperature"),
    ]
}

fn system_status(ep) {
    e::enum_("system_status_code", access::STATE_GET, [
        "no_error", "missing_expansion_board", "missing_radio_module", "missing_command_module", "missing_master_rail",
        "missing_slave_rail_no_1", "missing_slave_rail_no_2", "pt1000_input_short_circuit", "pt1000_input_open_circuit",
        "error_on_one_or_more_output",
    ]).with_endpoint(ep).with_description("Main Controller Status")
}

fn controller(ep) {
    let applications = [];
    for n in 0..=20 { applications.push(n.to_string()); }
    [
        e::enum_("system_status_water", access::STATE_GET, ["hot_water_flow_in_pipes", "cool_water_flow_in_pipes"]).with_endpoint(ep).with_description("Main Controller Water Status"),
        e::enum_("multimaster_role", access::STATE_GET, ["invalid_unused", "master", "slave_1", "slave_2"]).with_endpoint(ep).with_description("Main Controller Role"),
        e::enum_("icon_application", access::STATE_GET, applications).with_endpoint(ep).with_description("Main Controller application"),
    ]
}

fn floor_temperature(ep) { e::numeric("temperature", access::STATE_GET).with_unit("°C").with_endpoint(ep).with_description("Floor temperature") }
