//! The definitions' `onEvent` handlers.

use std::sync::Arc;

use super::Zigbee;
use devices::{Action, Definition, DeviceEvent, Meta};
use protocol::types::{EntityId, Ieee};

impl Zigbee {
    /// The definition's `onEvent` actions for `event` (e.g. a Tuya `dataQuery` on
    /// `deviceAnnounce`), like zigbee2mqtt's onEvent extension: nothing for a disabled device;
    /// failures are logged like herdsman's `.catch`.
    pub(crate) fn run_on_event(self: &Arc<Self>, ieee: Ieee, event: DeviceEvent) {
        self.run_hooks(ieee, event, |def, meta| {
            self.registry().event_actions(def, event, meta)
        });
    }

    /// `deviceOptionsChanged`: the device's polls start again with its options now, and the
    /// definition's handlers of the options named `changed` run.
    pub fn device_options_changed(self: &Arc<Self>, ieee: Ieee, changed: &[String]) {
        if let Some(def) = self.device(ieee).and_then(|d| self.definition_for(&d)) {
            self.start_polls(ieee, &def);
        }
        self.run_hooks(ieee, DeviceEvent::OptionsChanged, |def, meta| {
            let registry = self.registry();
            registry.options_changed_actions(def, changed, meta)
        });
    }

    /// Runs the actions `of` gives for the device's definition, if that has hooks on `event`.
    fn run_hooks(
        self: &Arc<Self>,
        ieee: Ieee,
        event: DeviceEvent,
        of: impl FnOnce(&Definition, &Meta) -> Vec<Action>,
    ) {
        if self.host().device_options(ieee).disabled() {
            return;
        }
        let Some(dev) = self.device_snapshot(ieee).ok() else {
            return;
        };
        let Some(def) = self.definition_for(&dev) else {
            return;
        };
        if def.event_hooks(event).next().is_none() {
            return;
        }
        let cx = self.host().converter_context(EntityId::Device(ieee));
        let actions = of(&def, &cx.meta(&def, &dev));
        if actions.is_empty() {
            return;
        }
        let (this, ieee) = (self.clone(), ieee);
        self.tasks.spawn(async move {
            for a in &actions {
                if let Err(e) = this.execute(ieee, a).await {
                    tracing::error!("Failed to run {event:?} step of '{ieee}': {e:#}");
                }
            }
        });
    }
}
