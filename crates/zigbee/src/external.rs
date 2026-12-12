//! The device definitions and the user's own ones (zigbee2mqtt's external converters): saving or
//! removing an external script indexes the definitions again and swaps the registry, so every
//! device looks its definition up in the new one (zigbee2mqtt `resolveDevicesDefinitions(true)`).

use parking_lot::Mutex;
use std::sync::Arc;

use anyhow::anyhow;

use crate::{Changed, CoreError, CoreResult, Zigbee};
use devices::{ExternalError, ExternalFile, Registry};

/// The current registry. Its lock is a leaf: held only to take or replace the `Arc`.
pub(crate) struct Definitions {
    current: Mutex<Arc<Registry>>,
    /// One save or remove at a time, from writing the file to the swap, so none is lost.
    edit: Mutex<()>,
}

impl Definitions {
    pub(crate) fn new(registry: Registry) -> Self {
        Self {
            current: Mutex::new(Arc::new(registry)),
            edit: Mutex::new(()),
        }
    }

    pub(crate) fn current(&self) -> Arc<Registry> {
        self.current.lock().clone()
    }

    /// Runs `change` on the current registry and makes its result the current one.
    fn replace(
        &self,
        change: impl FnOnce(&Registry) -> Result<Registry, ExternalError>,
    ) -> Result<(), ExternalError> {
        let _edit = self.edit.lock();
        let new = change(&self.current())?;
        *self.current.lock() = Arc::new(new);
        Ok(())
    }
}

impl Zigbee {
    /// The scripts of the external definitions directory (`bridge/converters`).
    pub async fn external_definitions(&self) -> Vec<ExternalFile> {
        let registry = self.registry();
        tokio::task::spawn_blocking(move || registry.external_files())
            .await
            .unwrap_or_else(|e| {
                tracing::error!("Listing the external definitions failed: {e}");
                vec![]
            })
    }

    /// Writes the external script `name` (when it loads) and uses the definitions indexed again
    /// (zigbee2mqtt `converter/save`).
    pub async fn save_external_definition(
        self: &Arc<Self>,
        name: String,
        code: String,
    ) -> CoreResult<()> {
        self.change_definitions(move |r| r.save_external(&name, &code))
            .await
    }

    /// Removes the external script `name` and uses the definitions indexed again (zigbee2mqtt
    /// `converter/remove`).
    pub async fn remove_external_definition(self: &Arc<Self>, name: String) -> CoreResult<()> {
        self.change_definitions(move |r| r.remove_external(&name))
            .await
    }

    /// Indexing (and checking a script) is CPU work and file I/O: off the runtime's thread.
    async fn change_definitions(
        self: &Arc<Self>,
        change: impl FnOnce(&Registry) -> Result<Registry, ExternalError> + Send + 'static,
    ) -> CoreResult<()> {
        let this = self.clone();
        tokio::task::spawn_blocking(move || this.definitions.replace(change))
            .await
            .map_err(|e| anyhow!("indexing the device definitions failed: {e}"))??;
        // definitions, exposes and `supported` of the devices may have changed
        self.changed(Changed::Devices);
        Ok(())
    }
}

impl From<ExternalError> for CoreError {
    fn from(e: ExternalError) -> Self {
        CoreError::External(e)
    }
}
