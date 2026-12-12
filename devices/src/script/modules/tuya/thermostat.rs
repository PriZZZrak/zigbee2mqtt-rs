//! `tuya::*` legacy thermostat converters (lib/legacy.ts): the `tuya_thermostat` family, ETOP
//! and the weekly schedule. The meta herdsman reads is the converters' argument:
//! `#{ presets: #{ "0": "away", .. }, system_modes: #{..}, preset_to_system_mode: #{..} }` and
//! `#{ max_transitions, supported_modes: [..], first_day_dp, conversion: "saswell" }`.

use rhai::{FuncRegistration, Map, Module};

use crate::script::RhaiResult;
use crate::script::convert::{get_array, opt_u16};
use crate::vendors::tuya::{self as t, ModeTable, ThermostatMeta, WeeklySchedule};
use crate::{FromZigbee, ToZigbee};

/// `#{ "0": "away", "1": "schedule", .. }`, by ascending key.
fn mode_table(m: &Map, key: &str) -> RhaiResult<ModeTable> {
    let Some(table) = m.get(key) else {
        return Ok(ModeTable::new());
    };
    let Some(table) = table.read_lock::<Map>() else {
        return Err(format!("{key} must be a map").into());
    };
    let mut entries = table
        .iter()
        .map(|(k, v)| {
            let k = k
                .parse::<u8>()
                .map_err(|_| format!("{key}: '{k}' is not a number 0..255"))?;
            Ok((k, v.to_string()))
        })
        .collect::<RhaiResult<ModeTable>>()?;
    entries.sort_by_key(|(k, _)| *k);
    Ok(entries)
}

fn thermostat_meta(m: &Map) -> RhaiResult<ThermostatMeta> {
    Ok(ThermostatMeta {
        presets: mode_table(m, "presets")?,
        system_modes: mode_table(m, "system_modes")?,
        preset_to_system_mode: mode_table(m, "preset_to_system_mode")?,
    })
}

fn weekly_schedule(m: &Map) -> RhaiResult<WeeklySchedule> {
    let first_day_dp = opt_u16(m, "first_day_dp")
        .map(u8::try_from)
        .transpose()
        .map_err(|_| "first_day_dp must be 0..255")?;
    let saswell = match m.get("conversion").map(ToString::to_string) {
        None => false,
        Some(c) if c == "saswell" => true,
        Some(c) => return Err(format!("unknown weekly schedule conversion '{c}'").into()),
    };
    Ok(WeeklySchedule {
        max_transitions: opt_u16(m, "max_transitions").map_or(0, usize::from),
        supported_modes: get_array(m, "supported_modes")
            .into_iter()
            .filter_map(|v| v.as_int().ok())
            .collect(),
        first_day_dp,
        saswell,
    })
}

/// `(name, converter)` of plain converters of the vendor module, `$ty` of each.
macro_rules! plain {
    ($ty:ty; $($name:ident),* $(,)?) => {
        [$((stringify!($name), t::$name as fn() -> $ty)),*]
    };
}

pub(super) fn register(m: &mut Module) {
    for (name, f) in plain!(ToZigbee;
        tz_tuya_thermostat_child_lock,
        tz_tuya_thermostat_window_detection,
        tz_siterwell_thermostat_window_detection,
        tz_tuya_thermostat_valve_detection,
        tz_tuya_thermostat_auto_lock,
        tz_tuya_thermostat_current_heating_setpoint,
        tz_tuya_thermostat_calibration,
        tz_tuya_thermostat_min_temp,
        tz_tuya_thermostat_max_temp,
        tz_tuya_thermostat_boost_time,
        tz_tuya_thermostat_comfort_temp,
        tz_tuya_thermostat_eco_temp,
        tz_tuya_thermostat_away_preset,
        tz_tuya_thermostat_fan_mode,
        tz_tuya_thermostat_force,
        tz_tuya_thermostat_window_detect,
        tz_tuya_thermostat_schedule,
        tz_tuya_thermostat_schedule_programming_mode,
        tz_tuya_thermostat_week,
        tz_etop_thermostat_system_mode,
        tz_etop_thermostat_away_mode,
        tz_saswell_thermostat_current_heating_setpoint,
        tz_saswell_thermostat_mode,
        tz_saswell_thermostat_away,
        tz_saswell_thermostat_child_lock,
        tz_saswell_thermostat_window_detection,
        tz_saswell_thermostat_frost_detection,
        tz_saswell_thermostat_anti_scaling,
        tz_saswell_thermostat_calibration,
        tz_evanell_thermostat_current_heating_setpoint,
        tz_evanell_thermostat_system_mode,
        tz_evanell_thermostat_child_lock,
        tz_zs_thermostat_child_lock,
        tz_zs_thermostat_binary_one,
        tz_zs_thermostat_binary_two,
        tz_zs_thermostat_current_heating_setpoint,
        tz_zs_thermostat_current_heating_setpoint_auto,
        tz_zs_thermostat_comfort_temp,
        tz_zs_thermostat_openwindow_temp,
        tz_zs_thermostat_openwindow_time,
        tz_zs_thermostat_eco_temp,
        tz_zs_thermostat_preset_mode,
        tz_zs_thermostat_system_mode,
        tz_zs_thermostat_local_temperature_calibration,
        tz_zs_thermostat_away_setting,
        tz_zs_thermostat_local_schedule,
        tz_moes_s_thermostat_system_mode,
        tz_moes_s_thermostat_preset,
        tz_moes_s_thermostat_current_heating_setpoint,
        tz_moes_s_thermostat_boost_heating,
        tz_moes_s_thermostat_window_detection,
        tz_moes_s_thermostat_child_lock,
        tz_moes_s_thermostat_boost_heating_countdown_time_set,
        tz_moes_s_thermostat_temperature_calibration,
        tz_moes_s_thermostat_eco_mode,
        tz_moes_s_thermostat_eco_temperature,
        tz_moes_s_thermostat_max_temperature,
        tz_moes_s_thermostat_min_temperature,
        tz_moes_s_thermostat_schedule_programming,
        tz_woox_thermostat_child_lock,
        tz_woox_thermostat_current_heating_setpoint,
        tz_woox_thermostat_system_mode,
        tz_woox_away_mode,
        tz_woox_comfort_temperature,
        tz_woox_eco_temperature,
        tz_woox_local_temperature_calibration,
        tz_woox_window_detection_temperature,
        tz_woox_window_detection_time,
        tz_woox_boost_heating,
        tz_x5h_thermostat,
        tz_hy_thermostat,
    ) {
        FuncRegistration::new(name).set_into_module(m, f);
    }
    for (name, f) in plain!(FromZigbee;
        fz_etop_thermostat,
        fz_saswell_thermostat,
        fz_evanell_thermostat,
        fz_zs_thermostat,
        fz_moes_s_thermostat,
        fz_woox_thermostat,
        fz_hy_thermostat,
    ) {
        FuncRegistration::new(name).set_into_module(m, f);
    }
    for (name, f) in [
        (
            "fz_tuya_thermostat",
            (|meta| t::fz_tuya_thermostat(meta).into()) as fn(ThermostatMeta) -> Conv,
        ),
        ("tz_tuya_thermostat_system_mode", |meta| {
            t::tz_tuya_thermostat_system_mode(meta).into()
        }),
        ("tz_tuya_thermostat_force_to_mode", |meta| {
            t::tz_tuya_thermostat_force_to_mode(meta).into()
        }),
        ("tz_tuya_thermostat_preset", |meta| {
            t::tz_tuya_thermostat_preset(meta).into()
        }),
        ("tz_tuya_thermostat_away_mode", |meta| {
            t::tz_tuya_thermostat_away_mode(meta).into()
        }),
    ] {
        FuncRegistration::new(name).set_into_module(
            m,
            move |o: Map| -> RhaiResult<rhai::Dynamic> {
                Ok(f(thermostat_meta(&o)?).into_dynamic())
            },
        );
    }
    FuncRegistration::new("fz_x5h_thermostat").set_into_module(m, t::fz_x5h_thermostat);
    FuncRegistration::new("tz_woox_schedule")
        .set_into_module(m, |key: rhai::ImmutableString| t::tz_woox_schedule(&key));
    FuncRegistration::new("fz_weekly_schedule")
        .set_into_module(m, |o: Map| -> RhaiResult<FromZigbee> {
            Ok(t::fz_weekly_schedule(weekly_schedule(&o)?))
        });
    FuncRegistration::new("tz_weekly_schedule")
        .set_into_module(m, |o: Map| -> RhaiResult<ToZigbee> {
            Ok(t::tz_weekly_schedule(weekly_schedule(&o)?))
        });
}

/// A converter of either direction, for the table of converters taking the thermostat meta.
enum Conv {
    From(FromZigbee),
    To(ToZigbee),
}

impl From<FromZigbee> for Conv {
    fn from(c: FromZigbee) -> Self {
        Self::From(c)
    }
}

impl From<ToZigbee> for Conv {
    fn from(c: ToZigbee) -> Self {
        Self::To(c)
    }
}

impl Conv {
    fn into_dynamic(self) -> rhai::Dynamic {
        match self {
            Self::From(c) => rhai::Dynamic::from(c),
            Self::To(c) => rhai::Dynamic::from(c),
        }
    }
}
