//! The queues of [`devices::Action::Serialized`], per device or group and key.

use std::collections::HashMap;
use std::sync::Arc;

use parking_lot::Mutex;
use protocol::types::EntityId;

/// What runs holds the lock; the others wait for it in the order they came.
type Turn = Arc<tokio::sync::Mutex<()>>;

/// device or group -> key -> its queue
#[derive(Default)]
pub(super) struct Queues {
    entities: Mutex<HashMap<EntityId, HashMap<String, Turn>>>,
}

impl Queues {
    /// The queue of `owner` with `key`, to be locked while its actions run.
    pub(super) fn turn(&self, owner: EntityId, key: &str) -> Turn {
        let mut entities = self.entities.lock();
        let keys = entities.entry(owner).or_default();
        keys.entry(key.to_string()).or_default().clone()
    }

    /// Forgets the queues of the owner (it left or was removed); what waits in them still runs.
    pub(super) fn clear(&self, owner: EntityId) {
        self.entities.lock().remove(&owner);
    }

    #[cfg(test)]
    pub(super) fn len(&self, owner: EntityId) -> usize {
        self.entities.lock().get(&owner).map_or(0, HashMap::len)
    }
}
