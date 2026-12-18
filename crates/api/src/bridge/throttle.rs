//! The bridge's part of the `throttle` device option ([`crate::throttle`]): the
//! `<friendly_name>` state of received messages.

use std::sync::Arc;

use serde_json::{Map, Value as Json};
use tokio::time::Instant;

use super::Bridge;
use crate::throttle::{Gate, period};
use protocol::types::Ieee;

impl Bridge {
    /// `<friendly_name>` of a message the device sent: at most once per `throttle` seconds when
    /// the device has that option.
    pub(super) fn publish_received_state(self: &Arc<Self>, ieee: Ieee, message: Map<String, Json>) {
        let period = (self.app).read(|v| period(&v.config.device(ieee).options));
        let Some(period) = period else {
            return self.publish_device_state(ieee, message);
        };
        match self
            .throttles
            .lock()
            .gate(ieee, period, message, Instant::now())
        {
            Gate::Now(message) => self.publish_device_state(ieee, message),
            Gate::Held { flush_at: None } => {}
            Gate::Held { flush_at: Some(at) } => {
                let this = self.clone();
                self.tasks.spawn(async move {
                    tokio::time::sleep_until(at).await;
                    this.flush_throttled(ieee);
                });
            }
        }
    }

    /// The end of a device's window: the state held back, as it is cached now.
    fn flush_throttled(&self, ieee: Ieee) {
        let (period, cached) = self.app.read(|v| {
            let cached = v.config.settings().advanced.cache_state.then(|| {
                v.states
                    .get(ieee)
                    .map(|s| Map::clone(s))
                    .unwrap_or_default()
            });
            (period(&v.config.device(ieee).options), cached)
        });
        let message = (self.throttles.lock()).flush(ieee, Instant::now(), period, cached.as_ref());
        if let Some(message) = message {
            self.publish_device_state(ieee, message);
        }
    }

    /// A device that left or was removed: nothing it held back is published any more.
    pub(super) fn forget_throttled(&self, ieee: Ieee) {
        self.throttles.lock().forget(ieee);
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use serde_json::json;

    use super::super::test_support::test_bridge;
    use super::*;
    use app::{AppEvent, Event, Events};

    const YAML: &str = "homeassistant: false\ndevice_options:\n  throttle: 1\n  retain: true\n\
                        devices:\n  '0x0017880100000001':\n    friendly_name: spammer1\n";
    const D: Ieee = Ieee(0x0017_8801_0000_0001);

    fn msg(v: Json) -> Map<String, Json> {
        v.as_object().unwrap().clone()
    }

    /// The application's events of the device, handed to the bridge as its publisher does.
    fn deliver(bridge: &Arc<Bridge>, events: &mut Events) {
        while let Ok(e) = events.try_recv() {
            bridge.on_event(e);
        }
    }

    fn published(
        rx: &mut tokio::sync::broadcast::Receiver<Arc<crate::bus::Published>>,
    ) -> Vec<String> {
        std::iter::from_fn(|| rx.try_recv().ok())
            .filter(|p| p.topic == "spammer1")
            .map(|p| {
                assert!(p.retain);
                p.payload.to_string()
            })
            .collect()
    }

    /// zigbee2mqtt test/extensions/receive.test.ts "Should throttle multiple messages from
    /// spamming devices": `device_options.throttle: 1`, three reports at once give one message;
    /// two seconds later the latest; a fourth report, after the window, goes out at once.
    #[tokio::test(start_paused = true)]
    async fn throttles_received_messages_like_zigbee2mqtt() {
        let (bridge, bus, dir) = test_bridge("throttle", YAML);
        let mut rx = bus.subscribe();
        let mut events = bridge.app.subscribe("test");
        for t in [0.01, 0.02, 0.03] {
            bridge
                .app
                .publish_received(D, msg(json!({"temperature": t})));
        }
        deliver(&bridge, &mut events);
        assert_eq!(published(&mut rx), [r#"{"temperature":0.01}"#]);

        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(published(&mut rx), [r#"{"temperature":0.03}"#]);

        bridge
            .app
            .publish_received(D, msg(json!({"temperature": 0.04})));
        deliver(&bridge, &mut events);
        assert_eq!(published(&mut rx), [r#"{"temperature":0.04}"#]);

        // a state that isn't from a received message (a `/set` result, OTA progress) is never
        // held back, also within the window
        bridge
            .app
            .publish_state(D, msg(json!({"temperature": 0.05})));
        deliver(&bridge, &mut events);
        assert_eq!(published(&mut rx), [r#"{"temperature":0.05}"#]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A `/set` result published while a report is held: the end of the window publishes the
    /// state cached then, not the older one held.
    #[tokio::test(start_paused = true)]
    async fn a_held_state_never_overwrites_a_newer_one() {
        let (bridge, bus, dir) = test_bridge("throttle-newer", YAML);
        let mut rx = bus.subscribe();
        let mut events = bridge.app.subscribe("test");
        bridge.app.publish_received(D, msg(json!({"state": "ON"})));
        bridge
            .app
            .publish_received(D, msg(json!({"state": "ON", "power": 5})));
        bridge.app.publish_state(D, msg(json!({"state": "OFF"})));
        deliver(&bridge, &mut events);
        assert_eq!(
            published(&mut rx),
            [r#"{"state":"ON"}"#, r#"{"power":5,"state":"OFF"}"#]
        );
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(published(&mut rx), [r#"{"power":5,"state":"OFF"}"#]);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// A device removed while a state is held: the held state isn't published after the
    /// removal cleared its topic.
    #[tokio::test(start_paused = true)]
    async fn a_removed_device_publishes_nothing_held() {
        let (bridge, bus, dir) = test_bridge("throttle-removed", YAML);
        let mut rx = bus.subscribe();
        let mut events = bridge.app.subscribe("test");
        bridge.app.publish_received(D, msg(json!({"co2": 1})));
        bridge.app.publish_received(D, msg(json!({"co2": 2})));
        deliver(&bridge, &mut events);
        assert_eq!(published(&mut rx), [r#"{"co2":1}"#]);
        bridge.on_event(Event::App(AppEvent::DeviceRemoved {
            ieee: D,
            friendly_name: "spammer1".into(),
        }));
        let cleared: Vec<_> = std::iter::from_fn(|| rx.try_recv().ok())
            .filter(|p| p.topic == "spammer1")
            .map(|p| p.payload.to_string())
            .collect();
        assert_eq!(cleared, [""]);
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(published(&mut rx).is_empty());
        assert!(bridge.throttles.lock().is_empty());
        let _ = std::fs::remove_dir_all(dir);
    }
}
