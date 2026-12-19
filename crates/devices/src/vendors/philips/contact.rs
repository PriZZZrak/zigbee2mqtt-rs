//! `philips.m.contact()` (lib/philips.ts), the part scripts can't express: the `get` of the Hue
//! Secure contact sensor's attributes.

use crate::converters::determine_endpoint;
use crate::{Action, ToZigbee, ZclAction};

/// Keys with the attribute of `manuSpecificPhilipsContact` each reads.
const ATTRIBUTES: [(&str, &str); 4] = [
    ("contact", "contact"),
    ("tamper", "tamper"),
    ("contact_last_changed", "contactLastChange"),
    ("tamper_last_changed", "tamperLastChange"),
];

/// The `convertGet` of `philips.m.contact()`: reads from the endpoint with the cluster; a failed
/// read is only logged, as a device may not support the attribute.
pub fn contact_reads() -> ToZigbee {
    ToZigbee::new(ATTRIBUTES.map(|(key, _)| key)).on_get(|key, set| {
        let endpoint = determine_endpoint(set, 0xfc06);
        let attribute = ATTRIBUTES.iter().find(|(k, _)| *k == key).map(|(_, a)| *a);
        let read = ZclAction::read("manuSpecificPhilipsContact", attribute).endpoint(endpoint);
        Ok(vec![Action::Optional(Box::new(Action::Zcl(read)))])
    })
}
