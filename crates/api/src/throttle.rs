//! zigbee2mqtt's `throttle` device option (`lib/extension/receive.ts` `publishThrottle`): the
//! state from the messages of a device with `throttle: N` is published at most once per N
//! seconds. The first message goes out at once; the ones arriving within the window are held
//! back, and when the window ends the state as it is then goes out once.
//!
//! zigbee2mqtt throttles the receive extension's `publish`, so everything downstream of it
//! (the device topic, Home Assistant's `<name>/<endpoint>` topics and device triggers) sees
//! only the throttled messages. Here the bridge and the Home Assistant extension each gate the
//! [`app::AppEvent::StateChanged`] events of received messages with their own [`Throttles`]:
//! the same events through the same rule, so they publish at the same moments.

use std::collections::HashMap;
use std::time::Duration;

use serde_json::{Map, Value as Json};
use tokio::time::Instant;

use protocol::types::Ieee;

/// What [`Throttles::gate`] decided for a received message.
#[derive(Debug, PartialEq)]
pub(crate) enum Gate {
    /// Publish it now; a window starts.
    Now(Map<String, Json>),
    /// It is held back until the window ends: call [`Throttles::flush`] at `flush_at`, if set
    /// (it is set for the first message held in a window, the others wait for the same flush).
    Held { flush_at: Option<Instant> },
}

/// One throttled device: when it may publish again, and the latest message held back.
#[derive(Debug)]
struct Window {
    open_at: Instant,
    held: Option<Map<String, Json>>,
}

/// The windows of the throttled devices.
#[derive(Debug, Default)]
pub(crate) struct Throttles(HashMap<Ieee, Window>);

impl Throttles {
    /// Lets the state of a received message through now, or holds it back for the end of the
    /// window. `period` is the device's `throttle` option.
    pub(crate) fn gate(
        &mut self,
        ieee: Ieee,
        period: Duration,
        message: Map<String, Json>,
        now: Instant,
    ) -> Gate {
        if let Some(w) = self.0.get_mut(&ieee)
            && now < w.open_at
        {
            let first = w.held.replace(message).is_none();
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
        Gate::Now(message)
    }

    /// At the end of a window: the message to publish, if one was held. As zigbee2mqtt's
    /// trailing `publishEntityState`, it is the state cached now (`cached`, `None` when
    /// `advanced.cache_state` is off), so a state published meanwhile (a `/set` result, a
    /// scene) is not overwritten by an older one. The held message adds only what the cache
    /// doesn't keep (`action`, ...); without the cache it goes out as it is.
    ///
    /// A new window of `period` starts; with the option switched off meanwhile (`None`) the
    /// device is forgotten. Called early (a flush of an earlier window), it does nothing.
    pub(crate) fn flush(
        &mut self,
        ieee: Ieee,
        now: Instant,
        period: Option<Duration>,
        cached: Option<&Map<String, Json>>,
    ) -> Option<Map<String, Json>> {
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
        Some(match cached {
            Some(cached) => {
                let mut message = cached.clone();
                for (key, value) in held {
                    message.entry(key).or_insert(value);
                }
                message
            }
            None => held,
        })
    }

    /// Forgets a device that left or was removed, and what it held back.
    pub(crate) fn forget(&mut self, ieee: Ieee) {
        self.0.remove(&ieee);
    }

    #[cfg(test)]
    pub(crate) fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// A device's `throttle` option (seconds; zigbee2mqtt takes a number), if set above 0.
pub(crate) fn period(options: &Map<String, Json>) -> Option<Duration> {
    let secs = options.get("throttle")?.as_f64()?;
    (secs > 0.0 && secs.is_finite()).then(|| Duration::from_secs_f64(secs))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn msg(v: Json) -> Map<String, Json> {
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
        assert_eq!(
            th.gate(d, p, msg(json!({"co2": 1})), t0),
            Gate::Now(msg(json!({"co2": 1})))
        );
        // the first held message asks for a flush at the window's end, the next ones don't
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
        assert_eq!(th.flush(d, t0 + secs(59), Some(p), None), None);
        // window ends: the latest goes out, a new window starts
        assert_eq!(
            th.flush(d, t0 + p, Some(p), None),
            Some(msg(json!({"co2": 3})))
        );
        assert_eq!(
            th.gate(d, p, msg(json!({"co2": 4})), t0 + secs(61)),
            Gate::Held {
                flush_at: Some(t0 + secs(120))
            }
        );
        assert_eq!(
            th.flush(d, t0 + secs(120), Some(p), None),
            Some(msg(json!({"co2": 4})))
        );
        // a quiet window: the next message goes out at once
        assert_eq!(
            th.gate(d, p, msg(json!({"co2": 5})), t0 + secs(181)),
            Gate::Now(msg(json!({"co2": 5})))
        );
    }

    /// The review's example: a report is held, a `/set` result goes out meanwhile; the flush
    /// must not bring back the older `state`.
    #[test]
    fn flush_sends_the_state_cached_now() {
        let (d, p, t0) = (Ieee(1), secs(60), Instant::now());
        let mut th = Throttles::default();
        th.gate(d, p, msg(json!({"state": "ON"})), t0);
        th.gate(
            d,
            p,
            msg(json!({"state": "ON", "power": 5, "action": "single"})),
            t0 + secs(1),
        );
        // the cache after `/set` OFF at t0 + 2
        let cached = msg(json!({"state": "OFF", "power": 5}));
        assert_eq!(
            th.flush(d, t0 + p, Some(p), Some(&cached)),
            Some(msg(json!({"state": "OFF", "power": 5, "action": "single"})))
        );
    }

    #[test]
    fn devices_are_independent() {
        let (p, t0) = (secs(10), Instant::now());
        let mut th = Throttles::default();
        assert!(matches!(
            th.gate(Ieee(1), p, msg(json!({"a": 1})), t0),
            Gate::Now(_)
        ));
        assert!(matches!(
            th.gate(Ieee(2), p, msg(json!({"b": 1})), t0),
            Gate::Now(_)
        ));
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
        assert_eq!(th.flush(d, t0 + p, None, None), Some(msg(json!({"a": 2}))));
        assert!(th.0.is_empty());
    }

    #[test]
    fn a_forgotten_device_flushes_nothing() {
        let (d, p, t0) = (Ieee(1), secs(10), Instant::now());
        let mut th = Throttles::default();
        th.gate(d, p, msg(json!({"a": 1})), t0);
        th.gate(d, p, msg(json!({"a": 2})), t0);
        th.forget(d);
        assert!(th.0.is_empty());
        assert_eq!(th.flush(d, t0 + p, Some(p), None), None);
        // and its next message starts afresh
        assert!(matches!(
            th.gate(d, p, msg(json!({"a": 3})), t0 + p),
            Gate::Now(_)
        ));
    }
}
