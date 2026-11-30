// Diagnostics observer for raw adapter bytes.
//
// This is the only hook between the transport and the bridge diagnostics
// recorder. It is installed once by `z2m-rs`; with no observer the hot path is
// one relaxed atomic load, so normal operation does not allocate or format.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

pub type FrameHook = dyn Fn(&str, &[u8]) + Send + Sync;
pub type MessageHook = dyn Fn(&str, &str, &str, &serde_json::Value) + Send + Sync;

static HOOK: OnceLock<RwLock<Option<Arc<FrameHook>>>> = OnceLock::new();
static MESSAGE_HOOK: OnceLock<RwLock<Option<Arc<MessageHook>>>> = OnceLock::new();
static ACTIVE: AtomicBool = AtomicBool::new(false);
static MESSAGE_ACTIVE: AtomicBool = AtomicBool::new(false);

/// Install the raw-frame observer. Replacing an observer is allowed for tests;
/// production installs it once during bridge startup.
pub fn set_frame_hook(hook: Arc<FrameHook>) {
    let lock = HOOK.get_or_init(|| RwLock::new(None));
    *lock.write().unwrap() = Some(hook);
    ACTIVE.store(true, Ordering::SeqCst);
}

pub fn clear_frame_hook() {
    if let Some(lock) = HOOK.get() {
        *lock.write().unwrap() = None;
    }
    ACTIVE.store(false, Ordering::SeqCst);
}

/// Install the decoded ZNP/ZDO message observer.
pub fn set_message_hook(hook: Arc<MessageHook>) {
    let lock = MESSAGE_HOOK.get_or_init(|| RwLock::new(None));
    *lock.write().unwrap() = Some(hook);
    MESSAGE_ACTIVE.store(true, Ordering::SeqCst);
}

pub fn clear_message_hook() {
    if let Some(lock) = MESSAGE_HOOK.get() {
        *lock.write().unwrap() = None;
    }
    MESSAGE_ACTIVE.store(false, Ordering::SeqCst);
}

/// `direction` is `rx` or `tx`. Calls from the transport read/write tasks.
pub fn frame(direction: &str, bytes: &[u8]) {
    if !ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    let Some(lock) = HOOK.get() else {
        return;
    };
    if let Some(hook) = lock.read().unwrap().as_ref() {
        hook(direction, bytes);
    }
}

/// `direction` is `rx` or `tx`; subsystem/command are upstream names.
pub fn message(direction: &str, subsystem: &str, command: &str, payload: &serde_json::Value) {
    if !MESSAGE_ACTIVE.load(Ordering::Relaxed) {
        return;
    }
    let Some(lock) = MESSAGE_HOOK.get() else {
        return;
    };
    if let Some(hook) = lock.read().unwrap().as_ref() {
        hook(direction, subsystem, command, payload);
    }
}
