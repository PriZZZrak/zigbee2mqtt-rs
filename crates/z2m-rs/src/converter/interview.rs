//! Bridge-owned interview lane.
//!
//! Converter `device.interview()` calls must not run on the single QuickJS
//! worker or on the serial converter host loop: a full interview takes tens of
//! seconds (CP-12 HIL: 29.35 s), and PERF-001 already showed that a 0.9 s
//! `prepareDefinition` spike is visible in reports. This lane runs at most one
//! interview at a time on a detached Tokio task, coalesces concurrent requests
//! for the same device and applies a cooldown so a `deviceAnnounce` storm
//! cannot start an unbounded interview loop.
//!
//! The lane is deliberately small: the bridge supplies the executor (resolve
//! device + `Device::re_interview`), which keeps controller/event-bus ownership
//! in `zigbee.rs` and lets tests inject a fake executor.

use std::collections::HashMap;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tokio::sync::{Notify, Semaphore};

type BoxFuture = Pin<Box<dyn Future<Output = Result<(), String>> + Send + 'static>>;
type Executor = Arc<dyn Fn(String, bool) -> BoxFuture + Send + Sync>;

pub struct InterviewLane {
    inner: Arc<Inner>,
}

struct Inner {
    timeout: Duration,
    cooldown: Duration,
    semaphore: Arc<Semaphore>,
    executor: Executor,
    inflight: Mutex<HashMap<String, Arc<Call>>>,
    recent: Mutex<HashMap<String, Instant>>,
}

struct Call {
    result: Mutex<Option<Result<(), String>>>,
    notify: Notify,
}

impl Default for Call {
    fn default() -> Self {
        Self {
            result: Mutex::new(None),
            notify: Notify::new(),
        }
    }
}

impl InterviewLane {
    /// `timeout` bounds one controller interview; `cooldown` suppresses repeat
    /// interviews of the same device after a completed attempt.
    pub fn new<F>(timeout: Duration, cooldown: Duration, executor: F) -> Self
    where
        F: Fn(String, bool) -> BoxFuture + Send + Sync + 'static,
    {
        Self {
            inner: Arc::new(Inner {
                timeout,
                cooldown,
                semaphore: Arc::new(Semaphore::new(1)),
                executor: Arc::new(executor),
                inflight: Mutex::new(HashMap::new()),
                recent: Mutex::new(HashMap::new()),
            }),
        }
    }

    /// Number of devices with an interview in flight or queued on the lane.
    pub fn inflight(&self) -> usize {
        self.inner.inflight.lock().unwrap().len()
    }

    pub async fn interview(&self, ieee: &str, ignore_cache: bool) -> Result<(), String> {
        if self.inner.cooldown > Duration::ZERO {
            let recent = self.inner.recent.lock().unwrap();
            if recent
                .get(ieee)
                .is_some_and(|at| at.elapsed() < self.inner.cooldown)
            {
                return Ok(());
            }
        }
        let (call, start) = {
            let mut inflight = self.inner.inflight.lock().unwrap();
            match inflight.get(ieee) {
                Some(call) => (Arc::clone(call), false),
                None => {
                    let call = Arc::new(Call::default());
                    inflight.insert(ieee.to_owned(), Arc::clone(&call));
                    (call, true)
                }
            }
        };
        if start {
            let inner = Arc::clone(&self.inner);
            let ieee = ieee.to_owned();
            let spawned = Arc::clone(&call);
            tokio::spawn(async move { inner.run(ieee, spawned, ignore_cache).await });
        }
        wait(&call).await
    }
}

impl Inner {
    async fn run(self: Arc<Self>, ieee: String, call: Arc<Call>, ignore_cache: bool) {
        // One interview at a time. Tasks wait here instead of occupying the
        // converter worker; the lane is bounded by the number of devices.
        let _permit = self.semaphore.acquire().await;
        let result =
            match tokio::time::timeout(self.timeout, (self.executor)(ieee.clone(), ignore_cache))
                .await
            {
                Ok(result) => result,
                Err(_) => Err(format!(
                    "interview of '{ieee}' timed out after {} s",
                    self.timeout.as_secs()
                )),
            };
        *call.result.lock().unwrap() = Some(result);
        {
            let mut inflight = self.inflight.lock().unwrap();
            if inflight
                .get(&ieee)
                .is_some_and(|current| Arc::ptr_eq(current, &call))
            {
                inflight.remove(&ieee);
            }
        }
        self.recent.lock().unwrap().insert(ieee, Instant::now());
        call.notify.notify_waiters();
    }
}

async fn wait(call: &Call) -> Result<(), String> {
    loop {
        if let Some(result) = call.result.lock().unwrap().clone() {
            return result;
        }
        call.notify.notified().await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn success_and_repeat_after_cooldown() {
        let runs = Arc::new(AtomicUsize::new(0));
        let lane = {
            let runs = Arc::clone(&runs);
            InterviewLane::new(
                Duration::from_secs(1),
                Duration::from_millis(50),
                move |_ieee, _ignore| {
                    runs.fetch_add(1, Ordering::Relaxed);
                    Box::pin(async { Ok(()) })
                },
            )
        };
        lane.interview("0x1", true).await.unwrap();
        // Within the cooldown the request is a no-op.
        lane.interview("0x1", true).await.unwrap();
        assert_eq!(runs.load(Ordering::Relaxed), 1);
        tokio::time::sleep(Duration::from_millis(70)).await;
        lane.interview("0x1", false).await.unwrap();
        assert_eq!(runs.load(Ordering::Relaxed), 2);
        assert_eq!(lane.inflight(), 0);
    }

    #[tokio::test]
    async fn timeout_returns_an_explicit_error() {
        let lane = InterviewLane::new(
            Duration::from_millis(30),
            Duration::ZERO,
            |_ieee, _ignore| {
                Box::pin(async {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    Ok(())
                })
            },
        );
        let error = lane.interview("0x2", true).await.unwrap_err();
        assert!(error.contains("timed out"), "{error}");
    }

    #[tokio::test]
    async fn concurrent_requests_for_one_device_coalesce() {
        let runs = Arc::new(AtomicUsize::new(0));
        let gate = Arc::new(Notify::new());
        let lane = {
            let runs = Arc::clone(&runs);
            let gate = Arc::clone(&gate);
            InterviewLane::new(
                Duration::from_secs(2),
                Duration::ZERO,
                move |_ieee, _ignore| {
                    runs.fetch_add(1, Ordering::Relaxed);
                    let gate = Arc::clone(&gate);
                    Box::pin(async move {
                        gate.notified().await;
                        Ok(())
                    })
                },
            )
        };
        let first = {
            let lane = lane.inner.clone();
            tokio::spawn(async move { InterviewLane { inner: lane }.interview("0x3", true).await })
        };
        let second = {
            let lane = lane.inner.clone();
            tokio::spawn(async move { InterviewLane { inner: lane }.interview("0x3", true).await })
        };
        tokio::time::sleep(Duration::from_millis(30)).await;
        assert_eq!(runs.load(Ordering::Relaxed), 1);
        gate.notify_waiters();
        first.await.unwrap().unwrap();
        second.await.unwrap().unwrap();
        assert_eq!(runs.load(Ordering::Relaxed), 1);
    }

    #[tokio::test]
    async fn interviews_are_serialized_across_devices() {
        let active = Arc::new(AtomicUsize::new(0));
        let peak = Arc::new(AtomicUsize::new(0));
        let lane = {
            let active = Arc::clone(&active);
            let peak = Arc::clone(&peak);
            InterviewLane::new(
                Duration::from_secs(2),
                Duration::ZERO,
                move |_ieee, _ignore| {
                    let active = Arc::clone(&active);
                    let peak = Arc::clone(&peak);
                    Box::pin(async move {
                        let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                        peak.fetch_max(now, Ordering::SeqCst);
                        tokio::time::sleep(Duration::from_millis(40)).await;
                        active.fetch_sub(1, Ordering::SeqCst);
                        Ok(())
                    })
                },
            )
        };
        let a = {
            let lane = lane.inner.clone();
            tokio::spawn(async move { InterviewLane { inner: lane }.interview("0xa", true).await })
        };
        let b = {
            let lane = lane.inner.clone();
            tokio::spawn(async move { InterviewLane { inner: lane }.interview("0xb", true).await })
        };
        a.await.unwrap().unwrap();
        b.await.unwrap().unwrap();
        assert_eq!(peak.load(Ordering::SeqCst), 1);
    }
}
