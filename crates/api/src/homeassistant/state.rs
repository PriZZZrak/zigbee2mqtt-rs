//! Device states seen by Home Assistant: message adjustments and device triggers.

use serde_json::{Map, Value as Json, json};

use tokio::time::Instant;

use super::{Discovery, Entity, Later};
use crate::throttle::{Gate, period};
use protocol::types::Ieee;

use super::mqtt::parse_discovery_topic;
use devices::PayloadExt;
use protocol::js;

impl Discovery {
    /// The state of a message the device sent: seen when the bridge publishes it, at most
    /// once per `throttle` seconds when the device has that option ([`crate::throttle`]).
    pub(super) fn on_received_state(&mut self, ieee: Ieee, message: Map<String, Json>) {
        let Some(period) = period(&self.cx.device_settings(ieee).options) else {
            return self.on_publish_entity_state(ieee, &message);
        };
        let now = Instant::now();
        match self.throttles.gate(ieee, period, message, now) {
            Gate::Now(message) => self.on_publish_entity_state(ieee, &message),
            Gate::Held { flush_at: None } => {}
            Gate::Held { flush_at: Some(at) } => self.after(at - now, Later::Throttled(ieee)),
        }
    }

    /// The end of a device's `throttle` window: the state held back, as it is cached now.
    pub(super) fn flush_throttled(&mut self, ieee: Ieee) {
        let period = period(&self.cx.device_settings(ieee).options);
        let cached =
            (self.cx.settings().advanced.cache_state).then(|| Map::clone(&self.cx.state(ieee)));
        let message = (self.throttles).flush(ieee, Instant::now(), period, cached.as_ref());
        if let Some(message) = message {
            self.on_publish_entity_state(ieee, &message);
        }
    }

    /// `onPublishEntityState`
    pub(super) fn on_publish_entity_state(&mut self, ieee: Ieee, message: &Map<String, Json>) {
        let name = self.cx.friendly_name(ieee);
        // endpoint lights / covers: republish `<attr>_<endpoint>` as `<attr>` on `<name>/<endpoint>`
        let endpoints: Vec<String> = self
            .discovered
            .get(&Entity::Device(ieee))
            .map(|d| {
                d.messages
                    .keys()
                    .filter_map(|t| {
                        let (component, _, object_id) = parse_discovery_topic(t)?;
                        match component {
                            "light" => object_id.strip_prefix("light_"),
                            "cover" => object_id.strip_prefix("cover_"),
                            _ => None,
                        }
                        .map(str::to_string)
                    })
                    .collect()
            })
            .unwrap_or_default();
        for endpoint in endpoints {
            let suffix = format!("_{endpoint}");
            let payload: Map<String, Json> = message
                .iter()
                .filter_map(|(k, v)| {
                    k.strip_suffix(&suffix)
                        .filter(|base| !base.is_empty())
                        .map(|base| (base.to_string(), v.clone()))
                })
                .collect();
            if !payload.is_empty() {
                self.bus.publish(
                    &format!("{name}/{endpoint}"),
                    Json::Object(payload).to_string(),
                    false,
                );
            }
        }
        let Some(action) = message.get("action").filter(|a| js::truthy(a)) else {
            return;
        };
        // an empty action afterwards lets Home Assistant automations use the legacy sensor
        if self.options.homeassistant.legacy_action_sensor {
            self.cx
                .publish_state(ieee, Map::from_iter([("action".into(), json!(""))]));
        }
        let has_definition = self
            .cx
            .device(ieee)
            .is_some_and(|d| self.cx.definition_for(&d).is_some());
        if has_definition {
            let value = js::string(action);
            self.publish_device_trigger(ieee, "action", &value, false);
            self.bus.publish(&format!("{name}/action"), value, false);
        }
    }

    /// `publishDeviceTriggerDiscover`
    pub(super) fn publish_device_trigger(
        &mut self,
        ieee: Ieee,
        key: &str,
        value: &str,
        force: bool,
    ) {
        let entity = Entity::Device(ieee);
        let options = self.entity_options(&entity);
        if let Some(ha) = options.get("homeassistant") {
            let disabled = ha.is_null()
                || ha
                    .as_object()
                    .is_some_and(|o| o.get("device_automation").is_some_and(Json::is_null));
            if disabled {
                return;
            }
        }
        let trigger = format!("{key}_{value}");
        if !force
            && self
                .discovered
                .get(&entity)
                .is_some_and(|d| d.triggers.contains(&trigger))
        {
            return;
        }
        let Some(device) = self.device_payload(&entity, &options) else {
            return;
        };
        let topic = format!("device_automation/{ieee}/{trigger}/config");
        let payload = json!({
            "automation_type": "trigger",
            "type": key,
            "subtype": value,
            "payload": value,
            "topic": format!("{}/{}/{key}", self.options.base_topic, self.name(&entity)),
            "device": device,
            "origin": self.origin(),
        });
        self.publish(&topic, payload.to_string());
        self.discovered
            .entry(entity)
            .or_default()
            .triggers
            .insert(trigger);
    }
}

/// zigbee2mqtt `adjustMessageBeforePublish`: copies `color.hue` / `color.saturation` to `h` / `s`
/// and gives OTA capable devices an `update` with versions -1 until one is known.
pub fn adjust_message(message: &mut Map<String, Json>, supports_ota: bool) {
    if let Some(Json::Object(color)) = message.get_mut("color") {
        if let Some(h) = color.get("hue").cloned() {
            color.set("h", h);
        }
        if let Some(s) = color.get("saturation").cloned() {
            color.set("s", s);
        }
    }
    if supports_ota
        && message
            .get("update")
            .and_then(|u| u.get("latest_version"))
            .is_none_or(Json::is_null)
    {
        let mut update = match message.get("update") {
            Some(Json::Object(u)) => u.clone(),
            _ => Map::new(),
        };
        update.set("installed_version", -1);
        update.set("latest_version", -1);
        message.set("update", Json::Object(update));
    }
}
