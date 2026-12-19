//! `philips::*`: Philips Hue converters (lib/philips.ts).

use rhai::{FuncRegistration, Module};

use crate::vendors::philips;

pub(in crate::script) fn philips_module() -> Module {
    let mut m = Module::new();
    FuncRegistration::new("contact_reads").set_into_module(&mut m, philips::contact_reads);
    m
}
