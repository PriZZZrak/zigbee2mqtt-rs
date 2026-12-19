//! `bosch::*`: Bosch extends (lib/bosch.ts) that scripts can't express.

use rhai::{FuncRegistration, Module};

use crate::vendors::bosch;

pub(in crate::script) fn bosch_module() -> Module {
    let mut m = Module::new();
    m.set_var("MANUFACTURER_CODE", i64::from(bosch::MANUFACTURER_CODE));
    // boschGeneralExtend.handleRenamedCustomCluster(oldClusterName, newClusterName)
    FuncRegistration::new("handle_renamed_custom_cluster")
        .set_into_module(&mut m, bosch::handle_renamed_custom_cluster);
    // boschGeneralExtend.handleZclVersionReadRequest()
    FuncRegistration::new("handle_zcl_version_read_request")
        .set_into_module(&mut m, bosch::handle_zcl_version_read_request);
    // boschThermostatExtend.raWeeklySchedule()
    FuncRegistration::new("ra_weekly_schedule").set_into_module(&mut m, bosch::ra_weekly_schedule);
    m
}
