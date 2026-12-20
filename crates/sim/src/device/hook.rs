//! Commands a test answers itself: a manufacturer's cluster, or a standard one done differently.

use std::fmt;
use std::sync::Arc;

use super::{Attributes, SimDevice};

/// A cluster command a device received.
#[derive(Debug, Clone, Copy)]
pub struct Command<'a> {
    /// The endpoint it was sent to.
    pub endpoint: u8,
    /// Manufacturer code of the frame.
    pub manufacturer: Option<u16>,
    /// Command id.
    pub command: u8,
    /// Its payload.
    pub payload: &'a [u8],
}

/// What a device answers a [`Command`] with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answer {
    /// The status in the default response, sent when there is no `reply`.
    pub status: u8,
    /// Commands it sends back: (command id, payload).
    pub reply: Vec<(u8, Vec<u8>)>,
}

type Handler = dyn Fn(&Command<'_>, &mut Attributes) -> Option<Answer> + Send + Sync;

#[derive(Clone)]
pub(super) struct Hook {
    cluster: u16,
    handler: Arc<Handler>,
}

impl fmt::Debug for Hook {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut f = f.debug_struct("Hook");
        f.field("cluster", &self.cluster).finish_non_exhaustive()
    }
}

impl SimDevice {
    /// Handle the commands of `cluster` with `handler`. It gets the command and the cluster's
    /// attributes; the ones it changes are reported. With `None` the simulator handles the
    /// command as usual.
    pub fn on_command(
        mut self,
        cluster: u16,
        handler: impl Fn(&Command<'_>, &mut Attributes) -> Option<Answer> + Send + Sync + 'static,
    ) -> SimDevice {
        self.hooks.push(Hook {
            cluster,
            handler: Arc::new(handler),
        });
        self
    }

    /// The answer of the first hook that handles the command, and the attributes it changed.
    pub(super) fn run_hooks(
        &mut self,
        cluster: u16,
        command: &Command<'_>,
    ) -> Option<(Answer, Vec<u16>)> {
        let hooks: Vec<Hook> = (self.hooks.iter())
            .filter(|h| h.cluster == cluster)
            .cloned()
            .collect();
        let ep = self.endpoint_mut(command.endpoint)?;
        let before = ep.servers.get(&cluster)?.clone();
        let attributes = ep.servers.get_mut(&cluster)?;
        let answer = hooks
            .iter()
            .find_map(|h| (h.handler)(command, attributes))?;
        let changed = attributes
            .iter()
            .filter(|(id, v)| before.get(id) != Some(v));
        let changed = changed.map(|(id, _)| *id).collect();
        Some((answer, changed))
    }
}
