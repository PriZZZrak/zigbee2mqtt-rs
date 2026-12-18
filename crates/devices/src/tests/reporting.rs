//! Reading the configure reporting actions of a definition in tests.

use crate::{Action, ReportingItem, ZclAction};

/// The cluster, endpoint and item of a configure reporting of one attribute (`None`: another
/// action).
pub(super) fn reporting_of(a: &ZclAction) -> Option<(&str, Option<u8>, &ReportingItem)> {
    match a {
        ZclAction::ConfigureReporting {
            cluster,
            endpoint,
            items,
            ..
        } => match items.as_slice() {
            [item] => Some((cluster.as_str(), *endpoint, item)),
            _ => panic!("a reporting of several attributes: {items:?}"),
        },
        _ => None,
    }
}

/// [`reporting_of`] an [`Action::Zcl`].
pub(super) fn action_reporting(a: &Action) -> Option<(&str, Option<u8>, &ReportingItem)> {
    match a {
        Action::Zcl(z) => reporting_of(z),
        _ => None,
    }
}
