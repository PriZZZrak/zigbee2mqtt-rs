//! `zosung::*`: the Zosung IR blasters' clusters and converters (`lib/zosung.ts`).

use rhai::{FuncRegistration, Module};

use crate::vendors::zosung;

pub(in crate::script) fn zosung_module() -> Module {
    let mut m = Module::new();
    macro_rules! register {
        ($($name:ident),* $(,)?) => {
            $(FuncRegistration::new(stringify!($name)).set_into_module(&mut m, zosung::$name);)*
        };
    }
    register!(
        ir_transmit_cluster,
        ir_control_cluster,
        fz_send_ir_code_00,
        fz_send_ir_code_01,
        fz_send_ir_code_02,
        fz_send_ir_code_03,
        fz_send_ir_code_04,
        fz_send_ir_code_05,
        tz_ir_code_to_send,
        tz_learn_ir_code,
    );
    m
}
