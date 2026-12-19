"""herdsman's `fz.*` / `tz.*` (and vendor converters) -> their native equivalents, and converters
local to a device file (translations.local_converters).

`{BATTERY_META}`, `{COVER_META}`, `{THERMOSTAT_META}`, `{LIGHT_ARGS}`, `{LIGHT_META}`,
`{WEEKLY_SCHEDULE_META}` and `{TUYA_THERMOSTAT_META:<keys>}` stand for
the definition's meta the converter reads (`meta.DefinitionMeta.fill`). A converter mapped to None
is left out (herdsman's `ignore_*` converters only skip the "no converter" log).
"""

import json

from ..errors import Unsupported
from ..translations.local_converters import LOCAL

FZ = {
    **{
        f"fz.{k}": f"fz::{k}()"
        for k in (
            "command_on",
            "command_off",
            "command_off_with_effect",
            "command_recall",
            "command_store",
            "command_move_to_level",
            "command_step",
            "command_move",
            "command_stop",
            "command_move_to_color_temp",
            "command_move_color_temperature",
            "command_step_color_temperature",
            "command_enhanced_move_to_hue_and_saturation",
            "command_move_to_hue_and_saturation",
            "command_step_hue",
            "command_step_saturation",
            "command_color_loop_set",
            "command_move_to_color",
            "command_move_hue",
            "command_move_to_saturation",
            "command_move_to_hue",
            "command_stop_move_step",
            "occupancy",
            "occupancy_with_timeout",
            "identify",
            "ias_smoke_alarm_1",
            "ias_occupancy_alarm_1_with_timeout",
            "ias_no_alarm",
            "ias_siren",
            "ias_gas_alarm_2",
            "ias_occupancy_alarm_2",
            "ias_occupancy_only_alarm_2",
            "ias_sos_alarm_2",
            "ias_alarm_only_alarm_1",
            "ias_carbon_monoxide_alarm_1_gas_alarm_2",
            "ias_enroll",
            "ias_vibration_alarm_1_with_timeout",
            "ias_ace_occupancy_with_timeout",
        )
    },
    "fz.temperature": "fz::temperature()",
    "fz.humidity": "fz::humidity()",
    "fz.pressure": "fz::pressure()",
    "fz.battery": "fz::battery({BATTERY_META})",
    "fz.power_source": "fz::power_source()",
    "fz.device_temperature": "fz::device_temperature()",
    "fz.command_toggle": "fz::command_toggle()",
    "fz.linkquality_from_basic": "fz::linkquality_from_basic()",
    **{
        f"fz.ias_{k}_alarm_1": f"fz::ias_{k}_alarm_1()"
        for k in ("occupancy", "contact", "water_leak", "gas", "carbon_monoxide", "vibration")
    },
    **{
        f"fz.ias_{k}_alarm_1_report": f"fz::ias_{k}_alarm_1_report()"
        for k in ("occupancy", "contact", "water_leak", "gas", "carbon_monoxide", "vibration")
    },
    **{
        f"fz.ignore_{k}": None
        for k in (
            "occupancy_report",
            "humidity_report",
            "illuminance_report",
            "pressure_report",
            "power_report",
            "light_brightness_report",
            "light_color_colortemp_report",
            "electrical_measurement",
            "metering",
            "basic_report",
            "temperature_report",
            "onoff_report",
            "genOta",
            "time_read",
            "tuya_set_time",
            "zclversion_read",
            "poll_ctrl",
            "iaszone_attreport",
            "iaszone_report",
            "iaszone_statuschange",
            "genIdentify",
            "genLevelCtrl_report",
            "command_on",
            "command_off",
            "command_step",
            "command_stop",
            "multistate_report",
            "db_report",
            "thermostat_report",
            "tuya_raw",
            "haDiagnostic",
            "zigbee_ota",
            "ota_report",
        )
    },
    "fz.on_off": "fz::on_off()",
    "fz.electrical_measurement": "fz::electrical_measurement()",
    "fz.metering": "fz::metering()",
    "fz.ignore_basic_report": None,
    "fz.ignore_temperature_report": None,
    **{
        f"fz.{k}": f"fz::{k}()"
        for k in (
            "co2",
            "soil_moisture",
            "occupancy_timeout",
            "hw_version",
            "command_on_state",
            "command_off_state",
            "curtain_position_analog_output",
            "on_off_force_multiendpoint",
            "ewelink_action",
            "cover_position_via_brightness",
            "fan_speed",
            "command_arm",
            "command_arm_with_transaction",
            "command_emergency",
            "command_panic",
            "cover_state_via_onoff",
            "command_cover_open",
            "command_cover_close",
            "command_cover_stop",
            "lock",
            "lock_operation_event",
            "lock_programming_event",
            "lock_set_pin_code_response",
            "lock_pin_code_response",
            "lock_user_status_response",
            # a responder (an extend of converters only, allowed in from_zigbee)
            "lock_programming_event_read_pincode",
        )
    },
    "tuya.fz.power_outage_memory": "tuya::fz_power_outage_memory()",
    "tuya.fz.cover_options": "tuya::fz_cover_options()",
    "tuya.fz.cover_options_2": "tuya::fz_cover_options_2()",
    "tuya.fz.backlight_mode_off_on": "tuya::fz_backlight_mode_off_on()",
    "tuya.fz.backlight_mode_low_medium_high": "tuya::fz_backlight_mode_low_medium_high()",
    "tuya.fz.operation_mode": "tuya::fz_operation_mode()",
    "tuya.fz.multi_action": "tuya::fz_multi_action()",
    "tuya.fz.switch_scene": "tuya::fz_switch_scene()",
    "tuya.fz.ts0216_siren": "tuya::fz_ts0216_siren()",
    "tuya.fz.switch_type_curtain": "tuya::fz_switch_type_curtain()",
    "legacy.fz.tuya_switch": "tuya::fz_legacy_switch()",
    "legacy.fz.moes_switch": "tuya::fz_moes_switch()",
    "legacy.fz.tuya_dimmer": "tuya::fz_tuya_dimmer()",
    "legacy.fz.tuya_thermostat": "tuya::fz_tuya_thermostat({TUYA_THERMOSTAT_META:presets,preset_to_system_mode})",
    "legacy.fz.etop_thermostat": "tuya::fz_etop_thermostat()",
    "legacy.fz.tuya_thermostat_weekly_schedule_2": "tuya::fz_weekly_schedule({WEEKLY_SCHEDULE_META})",
    "legacy.fz.saswell_thermostat": "tuya::fz_saswell_thermostat()",
    "legacy.fz.evanell_thermostat": "tuya::fz_evanell_thermostat()",
    "legacy.fz.zs_thermostat": "tuya::fz_zs_thermostat()",
    "legacy.fz.moesS_thermostat": "tuya::fz_moes_s_thermostat()",
    "legacy.fz.woox_thermostat": "tuya::fz_woox_thermostat()",
    "legacy.fz.x5h_thermostat": "tuya::fz_x5h_thermostat()",
    "legacy.fz.hy_thermostat": "tuya::fz_hy_thermostat()",
    "legacy.fz.tuya_light_wz5": "tuya::fz_tuya_light_wz5()",
    "legacy.fz.ZB006X_settings": "tuya::fz_zb006x_settings()",
    # an extend: the converter and the timer publishing `running: false`
    "legacy.fz.tuya_cover": "tuya::fz_legacy_cover()",
    "legacy.fz.tuya_water_leak": "tuya::fz_water_leak()",
    "legacy.fz.nous_lcd_temperature_humidity_sensor": "tuya::fz_nous_lcd_sensor()",
    "legacy.fz.ZB003X": "tuya::fz_zb003x()",
    "legacy.fz.ZB003X_attr": "tuya::fz_zb003x_attr()",
    "legacy.fz.ZB003X_occupancy": "tuya::fz_zb003x_occupancy()",
    "legacy.fz.TS0222": "tuya::fz_ts0222()",
    "legacy.fz.tuya_air_quality": "tuya::fz_air_quality()",
    "legacy.fz.tuya_dinrail_switch": "tuya::fz_dinrail_switch()",
    "fz.cover_position_tilt": "fz::cover_position_tilt({COVER_META})",
    "fz.thermostat": "fz::thermostat({THERMOSTAT_META})",
    "fz.thermostat_weekly_schedule": "fz::thermostat_weekly_schedule()",
    "fz.hvac_user_interface": "fz::hvac_user_interface()",
    "fz.fan": "fz::fan()",
    "tuya.fz.TS110E": "tuya::fz_ts110e()",
    "tuya.fz.TS110E_light_type": "tuya::fz_ts110e_light_type()",
    "tuya.fz.TS110E_switch_type": "tuya::fz_ts110e_switch_type()",
    "tuya.fz.led_controller": "tuya::fz_led_controller()",
    "fz.brightness": "fz::brightness()",
    "fz.color_colortemp": "fz::color_colortemp()",
    "tuya.fz.switch_type": "tuya::fz_switch_type()",
    "tuya.fz.on_off_action": "tuya::fz_on_off_action()",
    "fz.command_status_change_notification_action": "fz::command_status_change_notification_action()",
    "tuya.fz.power_on_behavior_1": "tuya::fz_power_on_behavior_1()",
    "tuya.fz.power_on_behavior_2": "tuya::fz_power_on_behavior_2()",
    "tuya.fz.indicator_mode": "tuya::fz_indicator_mode()",
    "tuya.fz.relay_din_led_indicator": "tuya::fz_relay_din_led_indicator()",
    "fz.on_off_skip_duplicate_transaction": "fz::on_off_skip_duplicate_transaction()",
    "fz.power_on_behavior": "fz::power_on_behavior()",
    "fz.level_config": "fz::level_config()",
    "fz.lighting_ballast_configuration": "fz::lighting_ballast_configuration()",
    **{
        f"legrand.fzLegrand.{k}": f"legrand::fz_{k}()"
        for k in (
            "cluster_fc01",
            "binary_input_on_off",
            "binary_input_moving",
            "scenes",
            "master_switch_center",
            "power_alarm",
            "pilot_wire_mode",
        )
    },
    # meta.battery is the map of the Lumi converters
    "lumi.fromZigbee.lumi_specific": "lumi::fz_specific({BATTERY_META})",
    "lumi.fromZigbee.lumi_basic": "lumi::fz_basic({BATTERY_META})",
    "lumi.fromZigbee.lumi_curtain_position": "lumi::fz_curtain_position()",
    "lumi.fromZigbee.lumi_curtain_position_tilt": "lumi::fz_curtain_position_tilt()",
    "lumi.fromZigbee.lumi_curtain_status": "lumi::fz_curtain_status()",
    "lumi.fromZigbee.lumi_curtain_options": "lumi::fz_curtain_options()",
    # a responder (an extend of converters only, allowed in from_zigbee)
    "legrand.fzLegrand.stop_poll_on_checkin": "legrand::stop_poll_on_checkin()",
    # extends: the converter and the responder that answers the device
    **{f"zosung.fzZosung.zosung_send_ir_code_0{n}": f"zosung::fz_send_ir_code_0{n}()" for n in range(6)},
}
TZ = {
    "zosung.tzZosung.zosung_ir_code_to_send": "zosung::tz_ir_code_to_send()",
    "zosung.tzZosung.zosung_learn_ir_code": "zosung::tz_learn_ir_code()",
    **{
        f"tz.{k}": f"tz::{k}()"
        for k in (
            "identify",
            "squawk",
            "TYZB01_on_off",
            "thermostat_ac_louver_position",
            "cover_via_brightness",
            "fan_speed",
            "arm_mode",
            "lock",
            "pincode_lock",
            "lock_userstatus",
            "lock_auto_relock_time",
            "lock_sound_volume",
        )
    },
    # herdsman's generic tz.factory_reset (prepareDefinition) comes first and takes `reset`
    "tz.factory_reset": None,
    "tz.on_off": "tz::on_off()",
    "tz.battery_percentage_remaining": "tz::battery_percentage_remaining()",
    "tuya.tz.power_on_behavior_1": "tuya::tz_power_on_behavior_1()",
    "tuya.tz.switch_type": "tuya::tz_switch_type()",
    "tuya.tz.power_on_behavior_2": "tuya::tz_power_on_behavior_2()",
    "tuya.tz.do_not_disturb": "tuya::tz_do_not_disturb()",
    "tz.cover_state": "tz::cover_state()",
    "tz.cover_position_tilt": "tz::cover_position_tilt({COVER_META})",
    "tz.cover_mode": "tz::cover_mode()",
    **{
        f"tz.thermostat_{k}": f"tz::thermostat_{k}()"
        for k in (
            "local_temperature",
            "local_temperature_calibration",
            "system_mode",
            "running_state",
            "pi_heating_demand",
            "control_sequence_of_operation",
            "occupied_heating_setpoint",
            "unoccupied_heating_setpoint",
            "occupied_cooling_setpoint",
            "unoccupied_cooling_setpoint",
            "running_mode",
            "outdoor_temperature",
            "occupancy",
            "keypad_lockout",
            "temperature_display_mode",
            "temperature_setpoint_hold",
            "temperature_setpoint_hold_duration",
            "remote_sensing",
            "programming_operation_mode",
            "setpoint_raise_lower",
            "relay_status_log",
            "weekly_schedule",
            "clear_weekly_schedule",
            "min_heat_setpoint_limit",
            "max_heat_setpoint_limit",
            "min_cool_setpoint_limit",
            "max_cool_setpoint_limit",
        )
    },
    "tz.fan_mode": "tz::fan_mode()",
    "tuya.tz.cover_calibration": "tuya::tz_cover_calibration()",
    "tuya.tz.operation_mode": "tuya::tz_operation_mode()",
    "tuya.tz.ts0216_alarm": "tuya::tz_ts0216_alarm()",
    "tuya.tz.ts0216_duration": "tuya::tz_ts0216_duration()",
    "tuya.tz.ts0216_volume": "tuya::tz_ts0216_volume()",
    "tuya.tz.cover_reversal": "tuya::tz_cover_reversal()",
    "tuya.tz.moes_cover_calibration": "tuya::tz_moes_cover_calibration()",
    "tuya.tz.switch_type_curtain": "tuya::tz_switch_type_curtain()",
    "legacy.tz.tuya_switch_state": "tuya::tz_legacy_switch_state()",
    "legacy.tz.moes_switch": "tuya::tz_moes_switch()",
    "legacy.tz.nous_lcd_temperature_humidity_sensor": "tuya::tz_nous_lcd_sensor()",
    "legacy.tz.ZB003X": "tuya::tz_zb003x()",
    "legacy.tz.tuya_dimmer_state": "tuya::tz_tuya_dimmer_state()",
    "legacy.tz.tuya_thermostat_child_lock": "tuya::tz_tuya_thermostat_child_lock()",
    "legacy.tz.tuya_thermostat_window_detection": "tuya::tz_tuya_thermostat_window_detection()",
    "legacy.tz.tuya_thermostat_valve_detection": "tuya::tz_tuya_thermostat_valve_detection()",
    "legacy.tz.tuya_thermostat_auto_lock": "tuya::tz_tuya_thermostat_auto_lock()",
    "legacy.tz.tuya_thermostat_current_heating_setpoint": "tuya::tz_tuya_thermostat_current_heating_setpoint()",
    "legacy.tz.tuya_thermostat_calibration": "tuya::tz_tuya_thermostat_calibration()",
    "legacy.tz.tuya_thermostat_min_temp": "tuya::tz_tuya_thermostat_min_temp()",
    "legacy.tz.tuya_thermostat_max_temp": "tuya::tz_tuya_thermostat_max_temp()",
    "legacy.tz.tuya_thermostat_boost_time": "tuya::tz_tuya_thermostat_boost_time()",
    "legacy.tz.tuya_thermostat_comfort_temp": "tuya::tz_tuya_thermostat_comfort_temp()",
    "legacy.tz.tuya_thermostat_eco_temp": "tuya::tz_tuya_thermostat_eco_temp()",
    "legacy.tz.tuya_thermostat_away_preset": "tuya::tz_tuya_thermostat_away_preset()",
    "legacy.tz.tuya_thermostat_fan_mode": "tuya::tz_tuya_thermostat_fan_mode()",
    "legacy.tz.tuya_thermostat_force": "tuya::tz_tuya_thermostat_force()",
    "legacy.tz.tuya_thermostat_window_detect": "tuya::tz_tuya_thermostat_window_detect()",
    "legacy.tz.tuya_thermostat_schedule": "tuya::tz_tuya_thermostat_schedule()",
    "legacy.tz.tuya_thermostat_schedule_programming_mode": "tuya::tz_tuya_thermostat_schedule_programming_mode()",
    "legacy.tz.tuya_thermostat_week": "tuya::tz_tuya_thermostat_week()",
    "legacy.tz.siterwell_thermostat_window_detection": "tuya::tz_siterwell_thermostat_window_detection()",
    "legacy.tz.tuya_thermostat_system_mode": "tuya::tz_tuya_thermostat_system_mode({TUYA_THERMOSTAT_META:system_modes})",
    "legacy.tz.tuya_thermostat_force_to_mode": "tuya::tz_tuya_thermostat_force_to_mode({TUYA_THERMOSTAT_META:system_modes})",
    "legacy.tz.tuya_thermostat_preset": "tuya::tz_tuya_thermostat_preset({TUYA_THERMOSTAT_META:presets})",
    "legacy.tz.tuya_thermostat_away_mode": "tuya::tz_tuya_thermostat_away_mode({TUYA_THERMOSTAT_META:presets})",
    "legacy.tz.etop_thermostat_system_mode": "tuya::tz_etop_thermostat_system_mode()",
    "legacy.tz.etop_thermostat_away_mode": "tuya::tz_etop_thermostat_away_mode()",
    "legacy.tz.saswell_thermostat_current_heating_setpoint": "tuya::tz_saswell_thermostat_current_heating_setpoint()",
    "legacy.tz.saswell_thermostat_mode": "tuya::tz_saswell_thermostat_mode()",
    "legacy.tz.saswell_thermostat_away": "tuya::tz_saswell_thermostat_away()",
    "legacy.tz.saswell_thermostat_child_lock": "tuya::tz_saswell_thermostat_child_lock()",
    "legacy.tz.saswell_thermostat_window_detection": "tuya::tz_saswell_thermostat_window_detection()",
    "legacy.tz.saswell_thermostat_frost_detection": "tuya::tz_saswell_thermostat_frost_detection()",
    "legacy.tz.saswell_thermostat_anti_scaling": "tuya::tz_saswell_thermostat_anti_scaling()",
    "legacy.tz.saswell_thermostat_calibration": "tuya::tz_saswell_thermostat_calibration()",
    "legacy.tz.evanell_thermostat_current_heating_setpoint": "tuya::tz_evanell_thermostat_current_heating_setpoint()",
    "legacy.tz.evanell_thermostat_system_mode": "tuya::tz_evanell_thermostat_system_mode()",
    "legacy.tz.evanell_thermostat_child_lock": "tuya::tz_evanell_thermostat_child_lock()",
    "legacy.tz.zs_thermostat_child_lock": "tuya::tz_zs_thermostat_child_lock()",
    "legacy.tz.zs_thermostat_binary_one": "tuya::tz_zs_thermostat_binary_one()",
    "legacy.tz.zs_thermostat_binary_two": "tuya::tz_zs_thermostat_binary_two()",
    "legacy.tz.zs_thermostat_current_heating_setpoint": "tuya::tz_zs_thermostat_current_heating_setpoint()",
    "legacy.tz.zs_thermostat_current_heating_setpoint_auto": "tuya::tz_zs_thermostat_current_heating_setpoint_auto()",
    "legacy.tz.zs_thermostat_comfort_temp": "tuya::tz_zs_thermostat_comfort_temp()",
    "legacy.tz.zs_thermostat_openwindow_temp": "tuya::tz_zs_thermostat_openwindow_temp()",
    "legacy.tz.zs_thermostat_openwindow_time": "tuya::tz_zs_thermostat_openwindow_time()",
    "legacy.tz.zs_thermostat_eco_temp": "tuya::tz_zs_thermostat_eco_temp()",
    "legacy.tz.zs_thermostat_preset_mode": "tuya::tz_zs_thermostat_preset_mode()",
    "legacy.tz.zs_thermostat_system_mode": "tuya::tz_zs_thermostat_system_mode()",
    "legacy.tz.zs_thermostat_local_temperature_calibration": "tuya::tz_zs_thermostat_local_temperature_calibration()",
    "legacy.tz.zs_thermostat_away_setting": "tuya::tz_zs_thermostat_away_setting()",
    "legacy.tz.zs_thermostat_local_schedule": "tuya::tz_zs_thermostat_local_schedule()",
    "legacy.tz.moesS_thermostat_system_mode": "tuya::tz_moes_s_thermostat_system_mode()",
    "legacy.tz.moesS_thermostat_preset": "tuya::tz_moes_s_thermostat_preset()",
    "legacy.tz.moesS_thermostat_current_heating_setpoint": "tuya::tz_moes_s_thermostat_current_heating_setpoint()",
    "legacy.tz.moesS_thermostat_boost_heating": "tuya::tz_moes_s_thermostat_boost_heating()",
    "legacy.tz.moesS_thermostat_window_detection": "tuya::tz_moes_s_thermostat_window_detection()",
    "legacy.tz.moesS_thermostat_child_lock": "tuya::tz_moes_s_thermostat_child_lock()",
    "legacy.tz.moesS_thermostat_boostHeatingCountdownTimeSet": "tuya::tz_moes_s_thermostat_boost_heating_countdown_time_set()",
    "legacy.tz.moesS_thermostat_temperature_calibration": "tuya::tz_moes_s_thermostat_temperature_calibration()",
    "legacy.tz.moesS_thermostat_moesSecoMode": "tuya::tz_moes_s_thermostat_eco_mode()",
    "legacy.tz.moesS_thermostat_eco_temperature": "tuya::tz_moes_s_thermostat_eco_temperature()",
    "legacy.tz.moesS_thermostat_max_temperature": "tuya::tz_moes_s_thermostat_max_temperature()",
    "legacy.tz.moesS_thermostat_min_temperature": "tuya::tz_moes_s_thermostat_min_temperature()",
    "legacy.tz.moesS_thermostat_schedule_programming": "tuya::tz_moes_s_thermostat_schedule_programming()",
    "legacy.tz.woox_thermostat_child_lock": "tuya::tz_woox_thermostat_child_lock()",
    "legacy.tz.woox_thermostat_current_heating_setpoint": "tuya::tz_woox_thermostat_current_heating_setpoint()",
    "legacy.tz.woox_thermostat_system_mode": "tuya::tz_woox_thermostat_system_mode()",
    "legacy.tz.woox_away_mode": "tuya::tz_woox_away_mode()",
    "legacy.tz.woox_comfort_temperature": "tuya::tz_woox_comfort_temperature()",
    "legacy.tz.woox_eco_temperature": "tuya::tz_woox_eco_temperature()",
    "legacy.tz.woox_local_temperature_calibration": "tuya::tz_woox_local_temperature_calibration()",
    "legacy.tz.woox_window_detection_temperature": "tuya::tz_woox_window_detection_temperature()",
    "legacy.tz.woox_window_detection_time": "tuya::tz_woox_window_detection_time()",
    "legacy.tz.woox_boost_heating": "tuya::tz_woox_boost_heating()",
    "legacy.tz.x5h_thermostat": "tuya::tz_x5h_thermostat()",
    "legacy.tz.hy_thermostat": "tuya::tz_hy_thermostat()",
    "legacy.tz.woox_holidays_schedule": 'tuya::tz_woox_schedule("holidays_schedule")',
    "legacy.tz.woox_monday_schedule": 'tuya::tz_woox_schedule("monday_schedule")',
    "legacy.tz.woox_tuesday_schedule": 'tuya::tz_woox_schedule("tuesday_schedule")',
    "legacy.tz.woox_wednesday_schedule": 'tuya::tz_woox_schedule("wednesday_schedule")',
    "legacy.tz.woox_thursday_schedule": 'tuya::tz_woox_schedule("thursday_schedule")',
    "legacy.tz.woox_friday_schedule": 'tuya::tz_woox_schedule("friday_schedule")',
    "legacy.tz.woox_saturday_schedule": 'tuya::tz_woox_schedule("saturday_schedule")',
    "legacy.tz.woox_sunday_schedule": 'tuya::tz_woox_schedule("sunday_schedule")',
    "legacy.tz.tuya_thermostat_weekly_schedule": "tuya::tz_weekly_schedule({WEEKLY_SCHEDULE_META})",
    "legacy.tz.tuya_dimmer_level": "tuya::tz_tuya_dimmer_level()",
    "legacy.tz.tuya_light_wz5": "tuya::tz_tuya_light_wz5()",
    "legacy.tz.ZB006X_settings": "tuya::tz_zb006x_settings()",
    "legacy.tz.tuya_cover_control": "tuya::tz_legacy_cover_control()",
    "legacy.tz.tuya_data_point_test": "tuya::tz_data_point_test()",
    "legacy.tz.tuya_cover_options": "tuya::tz_legacy_cover_options()",
    "tuya.tz.TS110E_onoff_brightness": "tuya::tz_ts110e_onoff_brightness()",
    "tuya.tz.TS110E_options": "tuya::tz_ts110e_options()",
    "tuya.tz.TS110E_light_onoff_brightness": "tuya::tz_ts110e_light_onoff_brightness()",
    "tz.light_brightness_move": "tz::light_brightness_move()",
    # herdsman's legacy light converters; {LIGHT_ARGS}: the definition's light meta as options
    **{
        f"tz.{k}": f"tz::{k}({{LIGHT_ARGS}})"
        for k in (
            "light_onoff_brightness",
            "light_brightness_step",
            "light_color",
            "light_colortemp",
            "light_color_colortemp",
        )
    },
    **{
        f"tz.{k}": f"tz::{k}()"
        for k in (
            "light_colortemp_move",
            "light_colortemp_step",
            "light_colortemp_startup",
            "light_hue_saturation_move",
            "light_hue_saturation_step",
            "light_color_mode",
            "light_color_options",
            "effect",
        )
    },
    "tuya.tz.led_controller": "tuya::tz_led_controller()",
    "tuya.tz.led_control": "tuya::tz_led_control()",
    "tz.ignore_transition": 'tz::ignore("transition")',
    "tz.ignore_rate": 'tz::ignore("rate")',
    "tuya.tz.backlight_indicator_mode_1": "tuya::tz_backlight_indicator_mode_1()",
    "tuya.tz.backlight_indicator_mode_2": "tuya::tz_backlight_indicator_mode_2()",
    "tuya.tz.relay_din_led_indicator": "tuya::tz_relay_din_led_indicator()",
    "tz.power_on_behavior": "tz::power_on_behavior()",
    "tz.electrical_measurement_power": "tz::electrical_measurement_power()",
    "tz.metering_power": "tz::metering_power()",
    "tz.currentsummdelivered": "tz::currentsummdelivered()",
    "tz.warning": "tz::warning()",
    "tz.level_config": "tz::level_config()",
    "lumi.toZigbee.lumi_motion_sensitivity": "lumi::tz_motion_sensitivity()",
    "lumi.toZigbee.lumi_curtain_position_state": "lumi::tz_curtain_position_state()",
    "lumi.toZigbee.lumi_curtain_options": "lumi::tz_curtain_options()",
    "lumi.toZigbee.lumi_curtain_hand_open": "lumi::tz_curtain_hand_open()",
    "lumi.toZigbee.lumi_curtain_reverse": "lumi::tz_curtain_reverse()",
    "lumi.toZigbee.lumi_curtain_limits_calibration_ZNCLDJ14LM": "lumi::tz_curtain_limits_calibration_zncldj14lm()",
    "tz.ballast_config": "tz::ballast_config()",
    "sunricher.tz.setModel": "sunricher::tz_set_model()",
    **{
        f"legrand.tzLegrand.{k}": f"legrand::tz_{k}()"
        for k in ("led_mode", "identify", "legrand_device_mode", "auto_mode", "pilot_wire_mode", "power_alarm")
    },
}


def _local(name: str, kind: str) -> str:
    local = json.loads(name[len("LOCAL:") :])
    src = local.get("src", "")
    types = local.get("type")
    for needle, k, rhai in LOCAL:
        if needle in src and k == kind:
            # a translation shared by converters of several clusters takes theirs
            return rhai.replace("{CLUSTER}", json.dumps(local.get("cluster"))).replace(
                "{TYPES}", json.dumps(types if isinstance(types, list) else [types])
            )
    raise Unsupported(f"local converter {name[6:90]}")


def from_zigbee(name: str) -> str | None:
    """The Rhai of a `fromZigbee` converter name (`fz.on_off`, `LOCAL:{..}`)."""
    if name.startswith("LOCAL:"):
        return _local(name, "fz::")
    if name not in FZ:
        raise Unsupported(f"converter {name}")
    return FZ[name]


def to_zigbee(name: str) -> str | None:
    """The Rhai of a `toZigbee` converter name (`tz.on_off`, `LOCAL:{..}`)."""
    if name.startswith("LOCAL:"):
        return _local(name, "tz::")
    if name not in TZ:
        raise Unsupported(f"converter {name}")
    return TZ[name]
