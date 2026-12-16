// Aqara curtain code of lib/lumi.ts shared by several definitions: the lumiCurtain* extends
// and the limit calibration converters. Scripts use it with `import "curtain";`.

const LUMI = #{ manufacturer_code: 0x115f };

fn lumi_numeric(name, id, description, access, category, more) {
    numeric(#{
        name: name,
        cluster: "manuSpecificLumi",
        attribute: #{ id: id, type: 0x20 },
        description: description,
        manufacturer_code: lumi::MANUFACTURER_CODE,
        access: access,
        entity_category: category,
    } + more)
}

fn lumi_binary(name, attribute, description, access, category, value_on, value_off) {
    binary(#{
        name: name,
        value_on: value_on,
        value_off: value_off,
        cluster: "manuSpecificLumi",
        attribute: attribute,
        description: description,
        manufacturer_code: lumi::MANUFACTURER_CODE,
        access: access,
        entity_category: category,
    })
}

fn lumi_enum(name, id, lookup, description, access, category) {
    enum_lookup(#{
        name: name,
        lookup: lookup,
        cluster: "manuSpecificLumi",
        attribute: #{ id: id, type: 0x20 },
        description: description,
        manufacturer_code: lumi::MANUFACTURER_CODE,
        access: access,
        entity_category: category,
    })
}

// lumiCurtainSpeed
fn speed() {
    lumi_numeric("curtain_speed", 0x043b, "Speed of curtain movement", "ALL", "config", #{ unit: "%", value_min: 1, value_max: 100 })
}

// lumiCurtainManualOpenClose
fn manual_open_close() {
    lumi_binary("manual_open_close", "curtainHandOpen", "Gently pull to open/close the curtain automatically", "ALL", "config", ["ON", 1], ["OFF", 0])
}

// lumiCurtainAdaptivePullingSpeed
fn adaptive_pulling_speed() {
    lumi_binary("adaptive_pulling_speed", #{ id: 0x0442, type: 0x20 }, "The faster/slower the curtain is pulled manually, the faster/slower the curtain will move", "ALL", "config", ["ON", 1], ["OFF", 0])
}

// lumiCurtainManualStop
fn manual_stop() {
    lumi_binary("manual_stop", #{ id: 0x043a, type: 0x10 }, "Manually pulling the curtain during operation stops the motor", "ALL", "config", ["ON", 1], ["OFF", 0])
}

// lumiCurtainReverse
fn reverse() {
    binary(#{
        name: "reverse_direction",
        value_on: [true, 1],
        value_off: [false, 0],
        cluster: "closuresWindowCovering",
        attribute: "windowCoveringMode",
        description: "Whether the curtain direction is inverted",
        access: "ALL",
        entity_category: "config",
    })
}

// lumiCurtainStatus
fn status() {
    lumi_enum("status", 0x0421, [["closing", 0], ["opening", 1], ["stopped", 2], ["blocked", 3]], "Current status of the curtain (Opening, Closing, Stopped, Blocked)", "STATE", "diagnostic")
}

// lumiCurtainLastManualOperation
fn last_manual_operation() {
    lumi_enum("last_manual_operation", 0x0425, [["open", 1], ["close", 2], ["stop", 3]], "Last triggered manual operation", "STATE", "diagnostic")
}

// lumiCurtainPosition
fn position() {
    lumi_numeric("curtain_position", 0x041f, "Current position of the curtain", "STATE", "diagnostic", #{ unit: "%", value_min: 1, value_max: 100 })
}

// lumiCurtainTraverseTime
fn traverse_time() {
    lumi_numeric("traverse_time", 0x0403, "Time in seconds to get from one end to another", "STATE", "diagnostic", #{ unit: "sec" })
}

// lumiCurtainCalibrationStatus
fn calibration_status() {
    lumi_enum("calibration_status", 0x0426, [["not_calibrated", 0], ["half_calibrated", 1], ["fully_calibrated", 2]], "Calibration status of the curtain (Not calibrated, Half calibrated, Fully calibrated)", "STATE", "diagnostic")
}

// lumiCurtainCalibrated
fn calibrated() {
    lumi_binary("calibrated", "curtainCalibrated", "Indicates if this device is calibrated", "STATE", "diagnostic", [true, 1], [false, 0])
}

// lumiCurtainIdentifyBeep
fn identify_beep() {
    lumi_enum("identify_beep", 0x0404, [["short", 0], ["1_sec", 1], ["2_sec", 2]], "Device will beep for chosen time duration", "ALL", "config")
}

// `entity.write("manuSpecificLumi", {1031: {value, type: 0x20}}, manufacturerOptions.lumi)`:
// the calibration step (0 reset, 1 first end, 2 second end)
fn calibration_write(step) {
    zcl::write("manuSpecificLumi", 0x0407, "uint8", step, global::LUMI)
}

// lumi_curtain_limits_calibration: start, end or reset the calibration; other values do nothing
fn tz_limits_calibration() {
    #{ key: ["limits_calibration"],
       convert_set: |key, value, meta| {
           assert_string(value);
           switch value.to_lower() {
               "start" => [calibration_write(1)],
               "end" => [calibration_write(2)],
               "reset" => [calibration_write(0)],
               _ => [],
           }
       } }
}

// A step that only logs, when the steps before it are done.
fn log_step(text) {
    zcl::computed(|meta| { log_info(text); [] })
}

// waitForStateTransition([2, 3], [2, 3]) of lumi_curtain_automatic_calibration_ZNCLDJ01LM:
// the status (0x0421) every 500 ms, until it isn't stopped / blocked, then until it is again.
// A failed read ends the calibration (herdsman's promise never settles, so it stops too).
fn wait_status(moving) {
    zcl::read_then(zcl::read("manuSpecificLumi", [0x0421]), |values, meta| {
        let s = values["1057"];
        let stopped = s == 2 || s == 3;
        let next = if !moving && !stopped {
            [zcl::wait(500), wait_status(true)]
        } else if moving && stopped {
            []
        } else {
            [zcl::wait(500), wait_status(moving)]
        };
        #{ actions: next }
    })
}

// goToLiftPercentage
fn go_to(percent) {
    zcl::command("closuresWindowCovering", "goToLiftPercentage", #{ percentageliftvalue: percent })
}

// lumi_curtain_automatic_calibration_ZNCLDJ01LM: unless calibrated, reset the calibration, move
// to one end, set it, move to the other, set it.
fn tz_automatic_calibration() {
    #{ key: ["automatic_calibration"],
       convert_set: |key, value, meta| zcl::read_then(zcl::read("manuSpecificLumi", ["curtainCalibrated"]), |values, meta| {
           if js_truthy(values.curtainCalibrated) {
               log_info("End positions already calibrated. Reset the calibration before proceeding.");
               return #{ actions: [] };
           }
           #{ actions: [
               calibration_write(0),
               log_step("Starting the calibration process..."),
               zcl::wait(3000),
               go_to(100),
               log_step("Moving curtain and waiting to reach the end position."),
               wait_status(false),
               zcl::wait(1000),
               calibration_write(1),
               log_step("End position 1 has been set."),
               zcl::wait(3000),
               go_to(0),
               log_step("Moving curtain in the opposite direction and waiting to reach the end position."),
               wait_status(false),
               zcl::wait(1000),
               calibration_write(2),
               log_step("End position 2 has been set."),
               log_step("Calibration process completed."),
           ] }
       }) }
}
