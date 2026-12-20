//! What the NCP reports about sent frames (`messageSentHandler`), port of zigbee-herdsman's
//! ember `onMessageSent`: a failed delivery ends the wait for the response, and a group a frame
//! was sent to is registered, so the coordinator hears that group too.

use anyhow::anyhow;
use rsezsp::SlStatus;
use rsezsp::ezsp::command::SetMulticastTableEntry;
use rsezsp::types::aps::ApsFrame;
use tokio::sync::oneshot;

use crate::{AdapterError, COORDINATOR_ENDPOINT, Delivery};

/// `EmberOutgoingMessageType`: what isn't sent to one device
mod outgoing {
    pub const MULTICAST: u8 = 3;
    pub const MULTICAST_WITH_ALIAS: u8 = 4;
    pub const BROADCAST_WITH_ALIAS: u8 = 5;
    pub const BROADCAST: u8 = 6;
}
/// herdsman `EMBER_MIN_BROADCAST_ADDRESS`
const MIN_BROADCAST_ADDRESS: u16 = 0xfff8;
/// The destination endpoint of a group frame.
const ALL_ENDPOINTS: u8 = 0xff;

/// One `messageSentHandler` callback.
pub(super) struct Report {
    pub status: SlStatus,
    pub message_type: u8,
    pub destination: u16,
    pub frame: ApsFrame,
}

/// The frames whose delivery may still fail, and the groups the NCP receives.
pub(super) struct Sent {
    waiting: Vec<Waiting>,
    /// the groups in the NCP's multicast table, by index (herdsman `multicastTable`)
    multicast_table: Vec<u16>,
}

/// A frame sent to a device. The message tag isn't used to find it: herdsman found it
/// unreliable.
struct Waiting {
    nwk: u16,
    profile: u16,
    cluster: u16,
    sequence: u8,
    failed: oneshot::Sender<AdapterError>,
}

impl Sent {
    /// `multicast_table`: the groups startup registered, by index.
    pub fn new(multicast_table: Vec<u16>) -> Self {
        Self {
            waiting: vec![],
            multicast_table,
        }
    }

    /// The NCP accepted `frame` to `nwk` and gave it the APS `sequence` number.
    pub fn track(&mut self, nwk: u16, frame: &ApsFrame, sequence: u8) -> Delivery {
        // the requests that were answered or gave up
        self.waiting.retain(|w| !w.failed.is_closed());
        let (failed, delivery) = Delivery::pending();
        self.waiting.push(Waiting {
            nwk,
            profile: frame.profile_id,
            cluster: frame.cluster_id,
            sequence,
            failed,
        });
        delivery
    }

    /// Takes note of a callback; returns the multicast table entry to set, if any.
    pub fn report(&mut self, report: &Report) -> Option<SetMulticastTableEntry> {
        if report.status.is_delivery_failed() {
            self.failed(report);
            return None;
        }
        let Report { frame, .. } = report;
        let group = frame.group_id;
        let sent_to_group = report.status.is_ok()
            && report.message_type == outgoing::MULTICAST
            && frame.destination_endpoint == ALL_ENDPOINTS
            && group < MIN_BROADCAST_ADDRESS;
        if !sent_to_group || self.multicast_table.contains(&group) {
            return None;
        }
        let index = u8::try_from(self.multicast_table.len()).ok()?;
        self.multicast_table.push(group);
        Some(SetMulticastTableEntry {
            index,
            multicast_id: group,
            endpoint: COORDINATOR_ENDPOINT,
            network_index: 0,
        })
    }

    /// `group` couldn't be registered: the next frame to it tries again.
    pub fn not_registered(&mut self, group: u16) {
        self.multicast_table.retain(|g| *g != group);
    }

    fn failed(&mut self, report: &Report) {
        let Report {
            destination, frame, ..
        } = report;
        tracing::debug!(
            "~x~> DELIVERY_FAILED [indexOrDestination={destination} apsFrame={frame:?}]"
        );
        let kind = match report.message_type {
            outgoing::MULTICAST => "MULTICAST",
            outgoing::MULTICAST_WITH_ALIAS => "MULTICAST_WITH_ALIAS",
            outgoing::BROADCAST_WITH_ALIAS => "BROADCAST_WITH_ALIAS",
            outgoing::BROADCAST => "BROADCAST",
            // herdsman `deliveryFailedFor`
            _ => {
                let waiting = self.waiting.iter().position(|w| {
                    w.nwk == *destination
                        && w.sequence == frame.sequence
                        && w.profile == frame.profile_id
                        && w.cluster == frame.cluster_id
                        && !w.failed.is_closed()
                });
                if let Some(at) = waiting {
                    let e = anyhow!("Delivery failed for '{destination}'.");
                    let _ = self.waiting.swap_remove(at).failed.send(e.into());
                }
                return;
            }
        };
        tracing::error!("Delivery of {kind} failed for '{destination}'.");
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use rsezsp::types::aps::ApsOptions;

    use super::*;

    const DIRECT: u8 = 0;

    fn frame(cluster: u16, endpoint: u8, group: u16, sequence: u8) -> ApsFrame {
        ApsFrame {
            profile_id: 0x0104,
            cluster_id: cluster,
            source_endpoint: 1,
            destination_endpoint: endpoint,
            options: ApsOptions::NONE,
            group_id: group,
            sequence,
        }
    }

    fn report(status: SlStatus, message_type: u8, destination: u16, frame: ApsFrame) -> Report {
        Report {
            status,
            message_type,
            destination,
            frame,
        }
    }

    async fn failure(delivery: Delivery) -> Option<String> {
        let failed = tokio::time::timeout(Duration::from_secs(60), delivery.failed());
        failed.await.ok().map(|e| e.to_string())
    }

    /// herdsman `deliveryFailedFor`: target, APS sequence, profile and cluster have to match.
    #[tokio::test(start_paused = true)]
    async fn a_failed_delivery_ends_the_request_it_belongs_to() {
        // below EZSP 14 and from it on
        for status in [SlStatus(0x66), SlStatus(0x0c02)] {
            let mut sent = Sent::new(vec![]);
            let lamp = sent.track(0x1234, &frame(6, 1, 0, 0), 7);
            let others = [
                sent.track(0x1235, &frame(6, 1, 0, 0), 7),
                sent.track(0x1234, &frame(6, 1, 0, 0), 8),
                sent.track(0x1234, &frame(8, 1, 0, 0), 7),
            ];
            let failed = report(status, DIRECT, 0x1234, frame(6, 1, 0, 7));
            assert!(sent.report(&failed).is_none());
            assert_eq!(
                failure(lamp).await.as_deref(),
                Some("Delivery failed for '4660'.")
            );
            for other in others {
                assert_eq!(failure(other).await, None);
            }
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_delivered_frame_reports_nothing() {
        let mut sent = Sent::new(vec![]);
        let delivery = sent.track(0x1234, &frame(6, 1, 0, 0), 7);
        sent.report(&report(SlStatus::OK, DIRECT, 0x1234, frame(6, 1, 0, 7)));
        drop(sent);
        assert_eq!(failure(delivery).await, None);
    }

    /// The same APS sequence number comes back after 256 frames: the request that is over
    /// doesn't take the failure of the one that waits.
    #[tokio::test(start_paused = true)]
    async fn requests_that_are_over_are_forgotten() {
        let mut sent = Sent::new(vec![]);
        drop(sent.track(0x1234, &frame(6, 1, 0, 0), 7));
        let waits = sent.track(0x1234, &frame(6, 1, 0, 0), 7);
        assert_eq!(sent.waiting.len(), 1);
        let status = SlStatus::EMBER_DELIVERY_FAILED;
        sent.report(&report(status, DIRECT, 0x1234, frame(6, 1, 0, 7)));
        assert!(failure(waits).await.is_some());
    }

    /// herdsman: a group is registered once, at the next free index, for the first endpoint.
    #[test]
    fn a_group_is_registered_after_the_first_frame_to_it() {
        let mut sent = Sent::new(vec![0, 901, 0x0b84]);
        let to = |group| {
            report(
                SlStatus::OK,
                outgoing::MULTICAST,
                group,
                frame(6, 0xff, group, 1),
            )
        };
        let entry = sent.report(&to(5)).expect("registered");
        assert_eq!(
            (entry.index, entry.multicast_id, entry.endpoint),
            (3, 5, COORDINATOR_ENDPOINT)
        );
        assert!(sent.report(&to(5)).is_none(), "registered already");
        assert!(sent.report(&to(901)).is_none(), "registered at startup");
        assert_eq!(sent.report(&to(6)).map(|e| e.index), Some(4));

        sent.not_registered(6);
        assert_eq!(sent.report(&to(6)).map(|e| e.index), Some(4), "tried again");
    }

    #[test]
    fn other_frames_register_no_group() {
        let mut sent = Sent::new(vec![]);
        for other in [
            // a broadcast, whose APS group is its address
            report(
                SlStatus::OK,
                outgoing::BROADCAST,
                0xfffd,
                frame(6, 0xff, 0xfffd, 1),
            ),
            report(
                SlStatus::OK,
                outgoing::MULTICAST,
                0xfffd,
                frame(6, 0xff, 0xfffd, 1),
            ),
            report(SlStatus::OK, outgoing::MULTICAST, 5, frame(6, 1, 5, 1)),
            report(SlStatus(0x66), outgoing::MULTICAST, 5, frame(6, 0xff, 5, 1)),
            report(SlStatus::OK, DIRECT, 0x1234, frame(6, 0xff, 0, 1)),
        ] {
            assert!(sent.report(&other).is_none());
        }
    }
}
