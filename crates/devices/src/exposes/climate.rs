//! herdsman `Climate` exposes (`e.climate().withSetpoint(..)...`).

use serde_json::{Value as Json, json};

use super::{Expose, access};

/// herdsman's description of `withLocalTemperature()`.
pub const LOCAL_TEMPERATURE: &str = "Current temperature measured on the device";

/// The climate enum features (`withSystemMode`, ...): name, default access, default description.
pub const CLIMATE_ENUMS: &[(&str, i64, &str)] = &[
    ("system_mode", access::ALL, "Mode of this device"),
    (
        "running_state",
        access::STATE_GET,
        "The current running state",
    ),
    (
        "running_mode",
        access::STATE_GET,
        "The current running mode",
    ),
    ("fan_mode", access::ALL, "Mode of the fan"),
    ("swing_mode", access::ALL, "Swing mode"),
    (
        "preset",
        access::STATE_SET,
        "Mode of this device (similar to system_mode)",
    ),
    (
        "control_sequence_of_operation",
        access::STATE,
        "Operating environment of the thermostat",
    ),
    (
        "ac_louver_position",
        access::ALL,
        "AC louver position of this device",
    ),
];

fn values(modes: &[String]) -> Vec<Json> {
    modes.iter().map(|m| json!(m)).collect()
}

impl Expose {
    /// `e.climate()`
    pub fn climate() -> Self {
        Self {
            kind: "climate".into(),
            features: Some(vec![]),
            ..Default::default()
        }
    }

    /// `withSetpoint(property, min, max, step, access)`
    pub fn with_setpoint(self, property: &str, min: f64, max: f64, step: f64, a: i64) -> Self {
        self.with_feature(
            Self::numeric(property, a)
                .with_value_min(json_number(min))
                .with_value_max(json_number(max))
                .with_value_step(json_number(step))
                .with_unit("°C")
                .with_description("Temperature setpoint"),
        )
    }

    /// `withLocalTemperature(access, description)`
    pub fn with_local_temperature(self, a: i64, description: &str) -> Self {
        self.with_feature(
            Self::numeric("local_temperature", a)
                .with_unit("°C")
                .with_description(description),
        )
    }

    /// `withLocalTemperatureCalibration(min, max, step, access)`
    pub fn with_local_temperature_calibration(self, min: f64, max: f64, step: f64, a: i64) -> Self {
        self.with_feature(
            Self::numeric("local_temperature_calibration", a)
                .with_value_min(json_number(min))
                .with_value_max(json_number(max))
                .with_value_step(json_number(step))
                .with_unit("°C")
                .with_description("Offset to add/subtract to the local temperature"),
        )
    }

    /// An enum feature of the climate (`withSystemMode`, `withRunningState`, `withPreset`, ...).
    pub fn with_climate_enum(
        self,
        name: &str,
        modes: &[String],
        a: i64,
        description: &str,
    ) -> Self {
        let mut f = Self::enumeration(name, a, values(modes)).with_description(description);
        if name == "ac_louver_position" {
            f = f.with_label("AC louver position");
        }
        self.with_feature(f)
    }

    /// A climate enum feature with herdsman's default access and description.
    pub fn with_climate_enum_default(self, name: &str, modes: &[String]) -> Self {
        let (a, description) = CLIMATE_ENUMS
            .iter()
            .find(|(n, ..)| *n == name)
            .map_or((access::ALL, ""), |(_, a, d)| (*a, *d));
        self.with_climate_enum(name, modes, a, description)
    }

    /// `withPiHeatingDemand(access)` / `withPiCoolingDemand(access)` (`which`: heating / cooling)
    pub fn with_pi_demand(self, which: &str, a: i64) -> Self {
        let (label, demand) = if which == "cooling" {
            ("PI cooling demand", "demanded cooling")
        } else {
            ("PI heating demand", "demanded heat")
        };
        self.with_feature(
            Self::numeric(&format!("pi_{which}_demand"), a)
                .with_label(label)
                .with_value_min(0.into())
                .with_value_max(100.into())
                .with_unit("%")
                .with_description(&format!(
                    "Position of the valve (= {demand}) where 0% is fully closed and 100% is fully open"
                )),
        )
    }

    /// `withWeeklySchedule(modes, access)`: `heat` / `cool` in `modes` add those setpoints to a
    /// transition.
    pub fn with_weekly_schedule(self, modes: &[String], a: i64) -> Self {
        let days = [
            "monday",
            "tuesday",
            "wednesday",
            "thursday",
            "friday",
            "saturday",
            "sunday",
            "away_or_vacation",
        ];
        let day = Self::composite("day", "dayofweek", access::SET).with_feature(Self::enumeration(
            "day",
            access::SET,
            days.iter().map(|d| json!(d)).collect(),
        ));
        let day_of_week = Self::list("dayofweek", access::SET, day)
            .with_label("Day of week")
            .with_length_min(1)
            .with_length_max(8)
            .with_description("Days on which the schedule will be active.");
        let time = Self::composite("time", "transitionTime", access::SET)
            .with_feature(Self::numeric("hour", access::SET))
            .with_feature(Self::numeric("minute", access::SET))
            .with_description("Trigger transition X minutes after 00:00.");
        let mut transition =
            Self::composite("transition", "transition", access::SET).with_feature(time);
        if modes.iter().any(|m| m == "heat") {
            transition = transition.with_feature(
                Self::numeric("heatSetpoint", access::SET)
                    .with_label("Heat setpoint")
                    .with_description("Target heat setpoint"),
            );
        }
        if modes.iter().any(|m| m == "cool") {
            transition = transition.with_feature(
                Self::numeric("coolSetpoint", access::SET)
                    .with_label("Cool setpoint")
                    .with_description("Target cool setpoint"),
            );
        }
        let transitions = Self::list("transitions", access::SET, transition)
            .with_length_min(1)
            .with_length_max(10);
        self.with_feature(
            Self::composite("schedule", "weekly_schedule", a)
                .with_feature(day_of_week)
                .with_feature(transitions),
        )
    }

    /// `withSetpointChangeSource(access)`
    pub fn with_setpoint_change_source(self, a: i64) -> Self {
        let sources = ["manual", "schedule", "externally"].map(String::from);
        self.with_climate_enum(
            "setpoint_change_source",
            &sources,
            a,
            "Source of the current setpoint change",
        )
    }
}

/// A number as herdsman publishes it (integral values without a fraction).
fn json_number(v: f64) -> Json {
    crate::number_json(v)
}
