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

use tokio::time::Instant;

use super::seconds;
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
pub(super) struct Throttles(HashMap<Ieee, Window>);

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
    pub(super) fn forget(&mut self, ieee: Ieee) {
        self.0.remove(&ieee);
    }

    #[cfg(test)]
    pub(super) fn contains(&self, ieee: Ieee) -> bool {
        self.0.contains_key(&ieee)
    }
}

impl App {
    /// A received update of a device with `throttle`: cached right away, published now or at
    /// the end of the window.
    pub(super) fn publish_throttled(&self, ieee: Ieee, update: Payload, period: Duration) {
        let state = self.cache_state(ieee, update.clone());
        let gate = (self.lock().held.throttles).gate(ieee, period, update.clone(), Instant::now());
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
        let period = seconds(&self.device_settings(ieee).options, "throttle");
        let held = (self.lock().held.throttles).flush(ieee, Instant::now(), period);
        if let Some(held) = held {
            self.publish_state(ieee, held);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value as Json, json};

    fn msg(v: Json) -> Payload {
        v.as_object().unwrap().clone()
    }

    fn secs(s: u64) -> Duration {
        Duration::from_secs(s)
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
