//! [`Delivery`]: what becomes of a frame after [`crate::Adapter::send_unicast`] accepted it.

use tokio::sync::oneshot;

use crate::AdapterError;

/// The delivery of a frame the coordinator accepted. EmberZNet reports a failed one only later
/// (`messageSentHandler`); Z-Stack and deCONZ confirm a frame before `send_unicast` returns, so
/// theirs has nothing to tell anymore ([`Delivery::default`]).
#[derive(Debug, Default)]
pub struct Delivery(Option<oneshot::Receiver<AdapterError>>);

impl Delivery {
    /// A delivery, and where to report that it failed. Dropping the sender reports nothing.
    #[must_use]
    pub fn pending() -> (oneshot::Sender<AdapterError>, Self) {
        let (failed, delivery) = oneshot::channel();
        (failed, Self(Some(delivery)))
    }

    /// Resolves with the error once the coordinator reports that the device didn't get the
    /// frame; never for a frame that was delivered, or whose delivery nobody reports.
    pub async fn failed(self) -> AdapterError {
        if let Some(failed) = self.0
            && let Ok(e) = failed.await
        {
            return e;
        }
        std::future::pending().await
    }
}
