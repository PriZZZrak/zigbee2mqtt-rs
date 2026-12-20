//! Lytko L101Ze.v2 line (`definitions/lytko/l101ze_v2*.rhai`, `base/l101ze_v2.rhai`): the
//! external converter L101Ze_z2m.js from the Lytko Telegram group (https://t.me/LytkoG). Expected
//! values are from its JS source and zigbee-herdsman's decoded attribute names, with the English
//! values and standard `contact` / `recovery` changes of the definition.

mod configure;
mod converters;
mod exposes;

use super::*;

/// The device with these endpoints, in order (the definition names them; routing needs them).
fn with_endpoints(model: &str, ids: &[u8]) -> DeviceRecord {
    let mut dev = device(model);
    dev.ep_list.clear();
    for &id in ids {
        dev.ep_list.push(id);
        dev.endpoint_mut(id);
    }
    dev
}
