//! zigbee2mqtt's `debounce` device option (`lib/extension/receive.ts` `publishDebounce`, with
//! the `debounce` package): the updates of a device with `debounce: N` are merged and published
//! once, N seconds after the last of them.
//!
//! As in zigbee2mqtt:
//! * the cached state is updated right away with the merged updates;
//! * a key listed in `debounce_ignore` whose value changes publishes what is pending first;
//! * any other publish of the device (a `/set` result, ..) removes its keys from what is
//!   pending, so the debounced message never brings back an older value
//!   (`onPublishEntityState`).

use std::collections::HashMap;
use std::time::Duration;

use serde_json::Value as Json;
use tokio::time::Instant;

use crate::App;
use devices::Payload;
use protocol::types::Ieee;

/// The merged updates of a device waiting to be published.
#[derive(Debug)]
struct Pending {
    due: Instant,
    payload: Payload,
    /// Tells the timer of this run from the one of an earlier run, flushed early.
    generation: u64,
}

/// What a device's timer finds when it wakes, see [`Debounces::due`].
#[derive(Debug, PartialEq)]
enum Due {
    /// Another update came meanwhile: wait until then.
    Later(Instant),
    /// Publish it.
    Now(Payload),
    /// Published early, or the device was forgotten: nothing to do.
    Gone,
}

/// The pending updates of the debounced devices.
#[derive(Debug, Default)]
pub(super) struct Debounces {
    pending: HashMap<Ieee, Pending>,
    generation: u64,
}

impl Debounces {
    /// zigbee2mqtt `isPayloadConflicted`: what is pending, taken to be published before
    /// `update`, when `update` changes a key of `ignore` that is pending. The comparison is
    /// JavaScript's `!==`, so an object or array value always conflicts.
    fn take_conflicting(
        &mut self,
        ieee: Ieee,
        update: &Payload,
        ignore: &[String],
    ) -> Option<Payload> {
        let pending = &self.pending.get(&ieee)?.payload;
        let conflicts =
            ignore.iter().any(
                |key| match (pending.get(key.as_str()), update.get(key.as_str())) {
                    (Some(old), Some(new)) => old != new || old.is_object() || old.is_array(),
                    _ => false,
                },
            );
        conflicts.then(|| self.pending.remove(&ieee).map(|p| p.payload))?
    }

    /// Merges `update` into what is pending, due `wait` from `now`. Returns the merged payload
    /// (to cache) and, for a new run, the generation and the time its timer waits for.
    fn add(
        &mut self,
        ieee: Ieee,
        update: Payload,
        wait: Duration,
        now: Instant,
    ) -> (Payload, Option<(u64, Instant)>) {
        let due = now + wait;
        if let Some(p) = self.pending.get_mut(&ieee) {
            p.due = due;
            p.payload.extend(update);
            return (p.payload.clone(), None);
        }
        self.generation += 1;
        let generation = self.generation;
        self.pending.insert(
            ieee,
            Pending {
                due,
                payload: update.clone(),
                generation,
            },
        );
        (update, Some((generation, due)))
    }

    /// The timer of run `generation` woke at `now`.
    fn due(&mut self, ieee: Ieee, generation: u64, now: Instant) -> Due {
        match self.pending.get(&ieee) {
            Some(p) if p.generation != generation => Due::Gone,
            Some(p) if now < p.due => Due::Later(p.due),
            Some(_) => self
                .pending
                .remove(&ieee)
                .map_or(Due::Gone, |p| Due::Now(p.payload)),
            None => Due::Gone,
        }
    }

    /// Another publish of the device: its keys are no longer pending.
    pub(super) fn published(&mut self, ieee: Ieee, update: &Payload) {
        if let Some(p) = self.pending.get_mut(&ieee) {
            p.payload.retain(|key, _| !update.contains_key(key));
        }
    }

    /// Forgets a device that left or was removed, and what was pending.
    pub(super) fn forget(&mut self, ieee: Ieee) {
        self.pending.remove(&ieee);
    }

    #[cfg(test)]
    pub(super) fn contains(&self, ieee: Ieee) -> bool {
        self.pending.contains_key(&ieee)
    }
}

/// A device's `debounce_ignore` option: the keys whose change publishes what is pending.
pub(super) fn ignored_keys(options: &serde_json::Map<String, Json>) -> Vec<String> {
    (options
        .get("debounce_ignore")
        .and_then(Json::as_array)
        .into_iter())
    .flatten()
    .filter_map(|k| k.as_str().map(str::to_string))
    .collect()
}

impl App {
    /// A received update of a device with `debounce`: merged into what is pending and cached
    /// right away, published `wait` after the device's last update.
    pub(super) fn publish_debounced(
        &self,
        ieee: Ieee,
        update: Payload,
        wait: Duration,
        ignore: &[String],
    ) {
        let conflicting = (self.lock().held.debounces).take_conflicting(ieee, &update, ignore);
        if let Some(earlier) = conflicting {
            self.publish_state(ieee, earlier);
        }
        let (pending, timer) = (self.lock().held.debounces).add(ieee, update, wait, Instant::now());
        self.cache_state(ieee, pending.clone());
        if let Some((generation, at)) = timer {
            let app = self.me.clone();
            self.tasks.spawn(async move {
                let mut at = at;
                loop {
                    tokio::time::sleep_until(at).await;
                    let Some(this) = app.upgrade() else { return };
                    let due = (this.lock().held.debounces).due(ieee, generation, Instant::now());
                    match due {
                        Due::Later(later) => at = later,
                        Due::Now(payload) => return this.publish_state(ieee, payload),
                        Due::Gone => return,
                    }
                }
            });
        }
        self.sync_groups_from_member(ieee, &pending);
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

    const D: Ieee = Ieee(1);

    #[test]
    fn updates_merge_until_the_last_one_is_old_enough() {
        let (w, t0) = (secs(1), Instant::now());
        let mut db = Debounces::default();
        let (merged, timer) = db.add(D, msg(json!({"a": 1, "b": 1})), w, t0);
        assert_eq!(merged, msg(json!({"a": 1, "b": 1})));
        let (generation, at) = timer.unwrap();
        assert_eq!(at, t0 + w);
        let (merged, timer) = db.add(D, msg(json!({"b": 2})), w, t0 + w / 2);
        assert_eq!((merged, timer), (msg(json!({"a": 1, "b": 2})), None));
        // the timer wakes before the last update is `wait` old: it waits longer
        assert_eq!(db.due(D, generation, at), Due::Later(t0 + w / 2 + w));
        assert_eq!(
            db.due(D, generation, t0 + w / 2 + w),
            Due::Now(msg(json!({"a": 1, "b": 2})))
        );
        assert!(!db.contains(D));
        assert_eq!(db.due(D, generation, t0 + secs(5)), Due::Gone);
    }

    #[test]
    fn a_changed_ignored_key_takes_what_is_pending() {
        let (w, t0) = (secs(1), Instant::now());
        let ignore = ["action".to_string()];
        let mut db = Debounces::default();
        let (_, first) = db.add(D, msg(json!({"action": "single", "x": 1})), w, t0);
        // the same value, or a key not listed, doesn't conflict
        assert_eq!(
            db.take_conflicting(D, &msg(json!({"action": "single", "x": 2})), &ignore),
            None
        );
        assert_eq!(db.take_conflicting(D, &msg(json!({"x": 2})), &ignore), None);
        assert_eq!(
            db.take_conflicting(D, &msg(json!({"action": "double"})), &ignore),
            Some(msg(json!({"action": "single", "x": 1})))
        );
        // a new run starts; the earlier run's timer finds nothing of its own
        let (_, second) = db.add(D, msg(json!({"action": "double"})), w, t0);
        assert_ne!(first.unwrap().0, second.unwrap().0);
        assert_eq!(db.due(D, first.unwrap().0, t0 + w), Due::Gone);
        assert_eq!(
            db.due(D, second.unwrap().0, t0 + w),
            Due::Now(msg(json!({"action": "double"})))
        );
    }

    #[test]
    fn objects_always_conflict() {
        let ignore = ["color".to_string()];
        let mut db = Debounces::default();
        db.add(D, msg(json!({"color": {"x": 1}})), secs(1), Instant::now());
        assert!(
            db.take_conflicting(D, &msg(json!({"color": {"x": 1}})), &ignore)
                .is_some()
        );
    }

    #[test]
    fn other_publishes_remove_their_keys() {
        let mut db = Debounces::default();
        let (_, timer) = db.add(
            D,
            msg(json!({"state": "ON", "power": 5})),
            secs(1),
            Instant::now(),
        );
        db.published(D, &msg(json!({"state": "OFF"})));
        let (generation, at) = timer.unwrap();
        assert_eq!(
            db.due(D, generation, at),
            Due::Now(msg(json!({"power": 5})))
        );
    }

    #[test]
    fn debounce_ignore_reads_the_keys() {
        let options = msg(json!({"debounce_ignore": ["action", 5, "click"]}));
        assert_eq!(ignored_keys(&options), ["action", "click"]);
        assert!(ignored_keys(&msg(json!({}))).is_empty());
    }
}
