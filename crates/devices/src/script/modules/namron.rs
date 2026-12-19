//! `namron::*`: Namron's converters (`namron.fromZigbee.*`, `namron.toZigbee.*`).

use rhai::{FuncRegistration, Module};

use crate::vendors::namron;

pub(in crate::script) fn namron_module() -> Module {
    let mut m = Module::new();
    FuncRegistration::new("fz_hvac_user_interface")
        .set_into_module(&mut m, namron::fz_hvac_user_interface);
    FuncRegistration::new("fz_thermostat").set_into_module(&mut m, namron::fz_thermostat);
    FuncRegistration::new("tz_thermostat").set_into_module(&mut m, namron::tz_thermostat);
    FuncRegistration::new("tz_thermostat_child_lock")
        .set_into_module(&mut m, namron::tz_thermostat_child_lock);
    m
}
