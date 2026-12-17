//! zigbee2mqtt's `throttle` device option (`lib/extension/receive.ts`): a device with
//! `throttle: N` publishes its state at most once per N seconds. The first message goes out
//! at once; the ones arriving within the window are held back, and the latest of them (the
//! full cached state, so nothing is lost) is published when the window ends.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use tokio::time::Instant;

use serde_json::{Map, Value as Json};

use super::Bridge;
use protocol::types::Ieee;

/// One throttled device: when it may publish again, and the message held back until then.
#[derive(Debug)]
pub(super) struct Window {
    open_at: Instant,
    held: Option<Map<String, Json>>,
}

/// The throttled devices.
#[derive(Debug, Default)]
pub(super) struct Throttles(HashMap<Ieee, Window>);

impl Throttles {
    /// Lets `message` through now (`Some`), or holds it back for the end of the window
    /// (`None`). `period` is the device's `throttle` option.
    pub(super) fn gate(
        &mut self,
        ieee: Ieee,
        period: Duration,
        message: Map<String, Json>,
        now: Instant,
    ) -> Option<Map<String, Json>> {
        match self.0.get_mut(&ieee) {
            Some(w) if now < w.open_at => {
                w.held = Some(message);
                None
            }
            _ => {
                self.0.insert(
                    ieee,
                    Window {
                        open_at: now + period,
                        held: None,
                    },
                );
                Some(message)
            }
        }
    }

    /// The held messages whose window has ended; each starts a new window of its `period`.
    /// Devices whose window ended with nothing held are forgotten.
    pub(super) fn due(
        &mut self,
        now: Instant,
        period: impl Fn(Ieee) -> Option<Duration>,
    ) -> Vec<(Ieee, Map<String, Json>)> {
        let mut out = vec![];
        self.0.retain(|ieee, w| {
            if now < w.open_at {
                return true;
            }
            match (w.held.take(), period(*ieee)) {
                (Some(message), Some(p)) => {
                    w.open_at = now + p;
                    out.push((*ieee, message));
                    true
                }
                // throttle switched off meanwhile: send what was held, then forget it
                (Some(message), None) => {
                    out.push((*ieee, message));
                    false
                }
                (None, _) => false,
            }
        });
        out
    }
}

/// A device's `throttle` option (seconds; zigbee2mqtt takes a number), if set above 0.
pub(super) fn period(options: &Map<String, Json>) -> Option<Duration> {
    let secs = options.get("throttle")?.as_f64()?;
    (secs > 0.0 && secs.is_finite()).then(|| Duration::from_secs_f64(secs))
}

impl Bridge {
    /// Publishes the held-back messages of throttled devices when their window ends.
    pub(super) fn spawn_throttle(self: &Arc<Self>) {
        let this = self.clone();
        self.tasks.spawn(async move {
            let mut tick = tokio::time::interval(Duration::from_millis(500));
            loop {
                tick.tick().await;
                let due = {
                    let app = &this.app;
                    let period = |ieee| app.read(|v| period(&v.config.device(ieee).options));
                    this.throttles.lock().due(Instant::now(), period)
                };
                for (ieee, message) in due {
                    this.publish_device_state(ieee, message);
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn msg(v: Json) -> Map<String, Json> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn period_reads_the_option() {
        assert_eq!(
            period(&msg(json!({"throttle": 60}))),
            Some(Duration::from_secs(60))
        );
        assert_eq!(
            period(&msg(json!({"throttle": 0.5}))),
            Some(Duration::from_millis(500))
        );
        assert_eq!(period(&msg(json!({"throttle": 0}))), None);
        assert_eq!(period(&msg(json!({"throttle": "60"}))), None);
        assert_eq!(period(&msg(json!({}))), None);
    }

    #[test]
    fn first_goes_out_then_latest_at_window_end() {
        let (d, p, t0) = (Ieee(1), Duration::from_secs(60), Instant::now());
        let mut th = Throttles::default();
        assert!(th.gate(d, p, msg(json!({"co2": 1})), t0).is_some());
        assert!(
            th.gate(d, p, msg(json!({"co2": 2})), t0 + Duration::from_secs(1))
                .is_none()
        );
        assert!(
            th.gate(d, p, msg(json!({"co2": 3})), t0 + Duration::from_secs(2))
                .is_none()
        );
        // window still open
        assert!(th.due(t0 + Duration::from_secs(59), |_| Some(p)).is_empty());
        // window ends: only the latest is sent, and a new window starts
        let due = th.due(t0 + Duration::from_secs(60), |_| Some(p));
        assert_eq!(due, vec![(d, msg(json!({"co2": 3})))]);
        assert!(
            th.gate(d, p, msg(json!({"co2": 4})), t0 + Duration::from_secs(61))
                .is_none()
        );
        // next window ends: co2 4 goes out
        let due = th.due(t0 + Duration::from_secs(120), |_| Some(p));
        assert_eq!(due, vec![(d, msg(json!({"co2": 4})))]);
        // a quiet window: the device is forgotten, its next message goes out at once
        assert!(
            th.due(t0 + Duration::from_secs(180), |_| Some(p))
                .is_empty()
        );
        assert!(
            th.gate(d, p, msg(json!({"co2": 5})), t0 + Duration::from_secs(181))
                .is_some()
        );
    }

    #[test]
    fn devices_are_independent() {
        let (p, t0) = (Duration::from_secs(10), Instant::now());
        let mut th = Throttles::default();
        assert!(th.gate(Ieee(1), p, msg(json!({"a": 1})), t0).is_some());
        assert!(th.gate(Ieee(2), p, msg(json!({"b": 1})), t0).is_some());
        assert!(th.gate(Ieee(1), p, msg(json!({"a": 2})), t0).is_none());
    }

    /// zigbee2mqtt test/extensions/receive.test.ts "Should throttle multiple messages from
    /// spamming devices": `device_options.throttle: 1`, three reports at once give one message;
    /// two seconds later the latest; a fourth report, after the window, goes out at once.
    #[tokio::test(start_paused = true)]
    async fn throttles_received_messages_like_zigbee2mqtt() {
        use app::{AppEvent, Event};

        let yaml = "homeassistant: false\ndevice_options:\n  throttle: 1\n  retain: true\n\
                    devices:\n  '0x0017880100000001':\n    friendly_name: spammer1\n";
        let (bridge, bus, dir) = super::super::test_support::test_bridge("throttle", yaml);
        let mut rx = bus.subscribe();
        bridge.spawn_throttle();
        let d = Ieee(0x0017_8801_0000_0001);
        let event = |t: f64, received: bool| {
            Event::App(AppEvent::StateChanged {
                ieee: d,
                state: msg(json!({"temperature": t})),
                received,
            })
        };
        let mut published = || -> Vec<(String, bool)> {
            std::iter::from_fn(|| rx.try_recv().ok())
                .filter(|p| p.topic == "spammer1")
                .map(|p| (p.payload.to_string(), p.retain))
                .collect()
        };

        for t in [0.01, 0.02, 0.03] {
            bridge.on_event(event(t, true));
        }
        assert_eq!(published(), [(r#"{"temperature":0.01}"#.to_string(), true)]);

        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(published(), [(r#"{"temperature":0.03}"#.to_string(), true)]);

        bridge.on_event(event(0.04, true));
        assert_eq!(published(), [(r#"{"temperature":0.04}"#.to_string(), true)]);

        // a state that isn't from a received message (a `/set` result, OTA progress) is never
        // held back, also within the window
        bridge.on_event(event(0.05, false));
        assert_eq!(published(), [(r#"{"temperature":0.05}"#.to_string(), true)]);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn throttle_removed_sends_held_and_forgets() {
        let (d, p, t0) = (Ieee(1), Duration::from_secs(10), Instant::now());
        let mut th = Throttles::default();
        th.gate(d, p, msg(json!({"a": 1})), t0);
        th.gate(d, p, msg(json!({"a": 2})), t0);
        assert_eq!(th.due(t0 + p, |_| None), vec![(d, msg(json!({"a": 2})))]);
        assert!(th.0.is_empty());
    }
}
