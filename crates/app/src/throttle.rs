//! zigbee2mqtt's `throttle` device option (`lib/extension/receive.ts` `publishThrottle`, with
//! `throttleit`): the state from the messages of a device with `throttle: N` is published at
//! most once per N seconds.
//!
//! As in zigbee2mqtt, each message updates the cached state right away. The first one is
//! published at once and starts a window; of the ones arriving within it only the latest update
//! is kept, and at the window's end it is published as any update is
//! ([`App::publish_state`]): merged over the state cached then, so its keys win over a value
//! published meanwhile (a `/set` result), in the cache too. Everything downstream (the device
//! topic, Home Assistant's `<name>/<endpoint>` topics and device triggers) sees only the
//! published states, as the [`crate::AppEvent::StateChanged`] events come only then.

use std::collections::HashMap;
use std::time::Duration;

use serde_json::Value as Json;
use tokio::time::Instant;

use crate::App;
use devices::Payload;
use protocol::types::Ieee;

/// What [`Throttles::gate`] decided for a received update.
#[derive(Debug, PartialEq)]
enum Gate {
    /// Publish it now; a window starts.
    Now,
    /// It is held back until the window ends: call [`Throttles::flush`] at `flush_at`, if set
    /// (it is set for the first update held in a window, the others wait for the same flush).
    Held { flush_at: Option<Instant> },
}

/// One throttled device: when it may publish again, and the latest update held back.
#[derive(Debug)]
struct Window {
    open_at: Instant,
    held: Option<Payload>,
}

/// The windows of the throttled devices.
#[derive(Debug, Default)]
pub(crate) struct Throttles(HashMap<Ieee, Window>);

impl Throttles {
    /// Lets a received update be published now, or holds it back for the end of the window
    /// (throttleit keeps only the latest arguments). `period` is the device's `throttle`.
    fn gate(&mut self, ieee: Ieee, period: Duration, update: Payload, now: Instant) -> Gate {
        if let Some(w) = self.0.get_mut(&ieee)
            && now < w.open_at
        {
            let first = w.held.replace(update).is_none();
            return Gate::Held {
                flush_at: first.then_some(w.open_at),
            };
        }
        self.0.insert(
            ieee,
            Window {
                open_at: now + period,
                held: None,
            },
        );
        Gate::Now
    }

    /// At the end of a window: the update to publish, if one was held. A new window of
    /// `period` starts; with the option switched off meanwhile (`None`) the device is
    /// forgotten. Called early (a flush of an earlier window), it does nothing.
    fn flush(&mut self, ieee: Ieee, now: Instant, period: Option<Duration>) -> Option<Payload> {
        let w = self.0.get_mut(&ieee)?;
        if now < w.open_at {
            return None;
        }
        let Some(held) = w.held.take() else {
            self.0.remove(&ieee);
            return None;
        };
        match period {
            Some(p) => w.open_at = now + p,
            None => {
                self.0.remove(&ieee);
            }
        }
        Some(held)
    }

    /// Forgets a device that left or was removed, and what it held back.
    pub(crate) fn forget(&mut self, ieee: Ieee) {
        self.0.remove(&ieee);
    }

    #[cfg(test)]
    pub(crate) fn contains(&self, ieee: Ieee) -> bool {
        self.0.contains_key(&ieee)
    }
}

/// A device's `throttle` option (seconds; zigbee2mqtt takes a number), if set above 0.
fn period(options: &serde_json::Map<String, Json>) -> Option<Duration> {
    let secs = options.get("throttle")?.as_f64()?;
    (secs > 0.0 && secs.is_finite()).then(|| Duration::from_secs_f64(secs))
}

impl App {
    /// [`Self::publish_state`] of a message the device sent (zigbee2mqtt's receive extension),
    /// which its `throttle` option may hold back. The cached state is updated right away.
    pub fn publish_received(&self, ieee: Ieee, update: Payload) {
        let Some(period) = period(&self.device_settings(ieee).options) else {
            return self.publish_state(ieee, update);
        };
        let state = self.cache_state(ieee, update.clone());
        let gate = (self.lock().throttles).gate(ieee, period, update.clone(), Instant::now());
        match gate {
            Gate::Now => self.emit(crate::AppEvent::StateChanged { ieee, state }),
            Gate::Held { flush_at: None } => {}
            Gate::Held { flush_at: Some(at) } => {
                let app = self.me.clone();
                self.tasks.spawn(async move {
                    tokio::time::sleep_until(at).await;
                    if let Some(app) = app.upgrade() {
                        app.flush_throttled(ieee);
                    }
                });
            }
        }
        self.sync_groups_from_member(ieee, &update);
    }

    /// The end of a device's window: the update held back, published as zigbee2mqtt's
    /// trailing `publishEntityState` does.
    fn flush_throttled(&self, ieee: Ieee) {
        let period = period(&self.device_settings(ieee).options);
        let held = (self.lock().throttles).flush(ieee, Instant::now(), period);
        if let Some(held) = held {
            self.publish_state(ieee, held);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn msg(v: Json) -> Payload {
        v.as_object().unwrap().clone()
    }

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
    }

    #[test]
    fn period_reads_the_option() {
        assert_eq!(period(&msg(json!({"throttle": 60}))), Some(secs(60)));
        assert_eq!(
            period(&msg(json!({"throttle": 0.5}))),
            Some(Duration::from_millis(500))
        );
        assert_eq!(period(&msg(json!({"throttle": 0}))), None);
        assert_eq!(period(&msg(json!({"throttle": "60"}))), None);
        assert_eq!(period(&msg(json!({}))), None);
    }

    #[test]
    fn first_goes_out_then_one_flush_per_window() {
        let (d, p, t0) = (Ieee(1), secs(60), Instant::now());
        let mut th = Throttles::default();
        assert_eq!(th.gate(d, p, msg(json!({"co2": 1})), t0), Gate::Now);
        // the first held update asks for a flush at the window's end, the next ones don't
        assert_eq!(
            th.gate(d, p, msg(json!({"co2": 2})), t0 + secs(1)),
            Gate::Held {
                flush_at: Some(t0 + p)
            }
        );
        assert_eq!(
            th.gate(d, p, msg(json!({"co2": 3})), t0 + secs(2)),
            Gate::Held { flush_at: None }
        );
        // too early: nothing
        assert_eq!(th.flush(d, t0 + secs(59), Some(p)), None);
        // window ends: the latest goes out, a new window starts
        assert_eq!(th.flush(d, t0 + p, Some(p)), Some(msg(json!({"co2": 3}))));
        assert_eq!(
            th.gate(d, p, msg(json!({"co2": 4})), t0 + secs(61)),
            Gate::Held {
                flush_at: Some(t0 + secs(120))
            }
        );
        assert_eq!(
            th.flush(d, t0 + secs(120), Some(p)),
            Some(msg(json!({"co2": 4})))
        );
        // a quiet window: the next update goes out at once
        assert_eq!(th.flush(d, t0 + secs(180), Some(p)), None);
        assert_eq!(
            th.gate(d, p, msg(json!({"co2": 5})), t0 + secs(181)),
            Gate::Now
        );
    }

    #[test]
    fn devices_are_independent() {
        let (p, t0) = (secs(10), Instant::now());
        let mut th = Throttles::default();
        assert_eq!(th.gate(Ieee(1), p, msg(json!({"a": 1})), t0), Gate::Now);
        assert_eq!(th.gate(Ieee(2), p, msg(json!({"b": 1})), t0), Gate::Now);
        assert!(matches!(
            th.gate(Ieee(1), p, msg(json!({"a": 2})), t0),
            Gate::Held { .. }
        ));
    }

    #[test]
    fn throttle_switched_off_sends_held_and_forgets() {
        let (d, p, t0) = (Ieee(1), secs(10), Instant::now());
        let mut th = Throttles::default();
        th.gate(d, p, msg(json!({"a": 1})), t0);
        th.gate(d, p, msg(json!({"a": 2})), t0);
        assert_eq!(th.flush(d, t0 + p, None), Some(msg(json!({"a": 2}))));
        assert!(!th.contains(d));
    }

    #[test]
    fn a_forgotten_device_flushes_nothing() {
        let (d, p, t0) = (Ieee(1), secs(10), Instant::now());
        let mut th = Throttles::default();
        th.gate(d, p, msg(json!({"a": 1})), t0);
        th.gate(d, p, msg(json!({"a": 2})), t0);
        th.forget(d);
        assert!(!th.contains(d));
        assert_eq!(th.flush(d, t0 + p, Some(p)), None);
        // and its next update starts afresh
        assert_eq!(th.gate(d, p, msg(json!({"a": 3})), t0 + p), Gate::Now);
    }
}

/// The option on an application: what it publishes and caches.
#[cfg(test)]
mod app_tests {
    use std::sync::Arc;

    use serde_json::json;

    use super::*;
    use crate::test_support::controller_with;
    use crate::{AppEvent, Event, Events};

    const D: Ieee = Ieee(0x0017_8801_0000_0001);
    const YAML: &str = "homeassistant: false\ndevice_options:\n  throttle: 1\n";

    fn app(name: &str) -> Arc<App> {
        let record = json!({
            "id": 2, "type": "Router", "ieeeAddr": D, "nwkAddr": 4660,
            "manufName": "Philips", "modelId": "unknown", "epList": [1],
            "endpoints": {}, "interviewCompleted": true, "meta": {}
        });
        controller_with(name, YAML, &[record])
    }

    fn msg(v: Json) -> Payload {
        v.as_object().unwrap().clone()
    }

    /// The `key` of every state published since the last call.
    fn published(events: &mut Events, key: &str) -> Vec<Json> {
        std::iter::from_fn(|| events.try_recv().ok())
            .filter_map(|e| match e {
                Event::App(AppEvent::StateChanged { ieee, state }) if ieee == D => {
                    Some(state.get(key).cloned().unwrap_or_default())
                }
                _ => None,
            })
            .collect()
    }

    /// zigbee2mqtt test/extensions/receive.test.ts "Should throttle multiple messages from
    /// spamming devices": `throttle: 1`, three reports at once give one message; at the
    /// window's end the latest; a report after the window goes out at once.
    #[tokio::test(start_paused = true)]
    async fn throttles_received_messages_like_zigbee2mqtt() {
        let app = app("throttle");
        let mut events = app.subscribe("test");
        for t in [0.01, 0.02, 0.03] {
            app.publish_received(D, msg(json!({"temperature": t})));
        }
        assert_eq!(published(&mut events, "temperature"), [json!(0.01)]);
        // the cache is updated right away (`state.set` in `publishThrottle`)
        assert_eq!(app.state(D)["temperature"], 0.03);

        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(published(&mut events, "temperature"), [json!(0.03)]);

        app.publish_received(D, msg(json!({"temperature": 0.04})));
        assert_eq!(published(&mut events, "temperature"), [json!(0.04)]);

        // a state that isn't from a received message (a `/set` result, OTA progress) is never
        // held back, also within the window
        app.publish_state(D, msg(json!({"temperature": 0.05})));
        assert_eq!(published(&mut events, "temperature"), [json!(0.05)]);
    }

    /// zigbee2mqtt's trailing `publishEntityState` merges the held update over the state cached
    /// then (`state.set`): its keys win over a `/set` result published meanwhile, in the cache
    /// too.
    #[tokio::test(start_paused = true)]
    async fn the_held_update_is_merged_over_the_cache() {
        let app = app("throttle-merge");
        let mut events = app.subscribe("test");
        app.publish_received(D, msg(json!({"state": "ON"})));
        app.publish_received(D, msg(json!({"state": "ON", "power": 5})));
        app.publish_state(D, msg(json!({"state": "OFF", "energy": 1})));
        assert_eq!(published(&mut events, "state"), [json!("ON"), json!("OFF")]);
        tokio::time::sleep(Duration::from_secs(2)).await;
        let flushed: Vec<_> = std::iter::from_fn(|| events.try_recv().ok())
            .filter_map(|e| match e {
                Event::App(AppEvent::StateChanged { state, .. }) => Some(state),
                _ => None,
            })
            .collect();
        assert_eq!(
            flushed,
            [msg(json!({"state": "ON", "power": 5, "energy": 1}))]
        );
        assert_eq!(app.state(D)["state"], "ON");
    }

    /// A device removed while an update is held: nothing is published after its removal.
    #[tokio::test(start_paused = true)]
    async fn a_forgotten_device_publishes_nothing_held() {
        let app = app("throttle-forgotten");
        let mut events = app.subscribe("test");
        app.publish_received(D, msg(json!({"co2": 1})));
        app.publish_received(D, msg(json!({"co2": 2})));
        assert_eq!(published(&mut events, "co2"), [json!(1)]);
        app.forget(D);
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert!(published(&mut events, "co2").is_empty());
    }
}
