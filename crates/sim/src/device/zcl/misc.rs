//! The clusters with a command or two: Identify, Poll Control, Door Lock, IAS Zone and IAS WD.

use std::time::Duration;

use zigbee_primitives::wire::{Reader, Truncated, Writer};
use zigbee_zcl::{Direction, Value, attr, cluster_id, command, response, status};

use super::Call;
use crate::device::values::{number, word};
use crate::device::{Context, DeviceState, Reaction, SimDevice, Task};
use crate::ncp::ReportTiming;

const LOCKED: f64 = 1.0;
const UNLOCKED: f64 = 2.0;

/// Poll Control counts in quarters of a second.
fn quarters(n: f64) -> Duration {
    Duration::from_millis(250).mul_f64(n.max(0.0))
}

impl Call<'_> {
    pub(super) fn misc(&mut self, r: &mut Reader<'_>) -> Result<u8, Truncated> {
        match self.cluster {
            cluster_id::IDENTIFY => self.identify(r),
            cluster_id::POLL_CONTROL => self.poll_control(r),
            cluster_id::DOOR_LOCK => Ok(self.door_lock()),
            cluster_id::IAS_ZONE => self.ias_zone(r),
            cluster_id::IAS_WD => Ok(match self.command {
                command::ias_wd::START_WARNING | command::ias_wd::SQUAWK => status::SUCCESS,
                _ => status::UNSUP_COMMAND,
            }),
            _ => Ok(status::UNSUP_COMMAND),
        }
    }

    fn identify(&mut self, r: &mut Reader<'_>) -> Result<u8, Truncated> {
        let time = attr::identify::IDENTIFY_TIME;
        match self.command {
            command::identify::IDENTIFY => {
                let seconds = r.u16()?;
                self.set(self.cluster, time, f64::from(seconds));
                // it counts down
                self.go(time, 0.0, Duration::from_secs(u64::from(seconds)));
            }
            command::identify::IDENTIFY_QUERY => {
                let left = self.get(self.cluster, time).filter(|t| *t > 0.0);
                if let Some(left) = left {
                    let left = word(left).to_le_bytes().to_vec();
                    self.reply(response::identify::IDENTIFY_QUERY_RESPONSE, left);
                }
            }
            command::identify::TRIGGER_EFFECT => {}
            _ => return Ok(status::UNSUP_COMMAND),
        }
        Ok(status::SUCCESS)
    }

    fn poll_control(&mut self, r: &mut Reader<'_>) -> Result<u8, Truncated> {
        use attr::poll_control as attribute;
        match self.command {
            command::poll_control::CHECK_IN_RESPONSE => {
                let (start, timeout) = (r.bool()?, r.u16()?);
                let own = self.get(self.cluster, attribute::FAST_POLL_TIMEOUT);
                let timeout = match timeout {
                    0 => own.unwrap_or(0.0),
                    n => f64::from(n),
                };
                if start {
                    self.reaction.listen = Some(quarters(timeout));
                }
            }
            command::poll_control::FAST_POLL_STOP => self.reaction.listen = Some(Duration::ZERO),
            command::poll_control::SET_LONG_POLL_INTERVAL => {
                let interval = f64::from(r.u32()?);
                self.device.long_poll = Some(quarters(interval));
                self.set(self.cluster, attribute::LONG_POLL_INTERVAL, interval);
            }
            command::poll_control::SET_SHORT_POLL_INTERVAL => {
                let interval = f64::from(r.u16()?);
                self.set(self.cluster, attribute::SHORT_POLL_INTERVAL, interval);
            }
            _ => return Ok(status::UNSUP_COMMAND),
        }
        Ok(status::SUCCESS)
    }

    fn door_lock(&mut self) -> u8 {
        let attribute = attr::door_lock::LOCK_STATE;
        let to = match self.command {
            command::door_lock::LOCK_DOOR => LOCKED,
            command::door_lock::UNLOCK_DOOR | command::door_lock::UNLOCK_WITH_TIMEOUT => UNLOCKED,
            command::door_lock::TOGGLE => match self.get(self.cluster, attribute) {
                Some(LOCKED) => UNLOCKED,
                _ => LOCKED,
            },
            _ => return status::UNSUP_COMMAND,
        };
        self.set(self.cluster, attribute, to);
        // a response has the id of its request
        self.reply(self.command, vec![status::SUCCESS]);
        status::SUCCESS
    }

    fn ias_zone(&mut self, r: &mut Reader<'_>) -> Result<u8, Truncated> {
        match self.command {
            command::ias_zone::ZONE_ENROLL_RESPONSE => {
                let (code, zone_id) = (r.u8()?, r.u8()?);
                let enrolled = code == 0;
                self.state.ias_enrolled = enrolled;
                let state = f64::from(u8::from(enrolled));
                self.set(self.cluster, attr::ias_zone::ZONE_STATE, state);
                self.set(self.cluster, attr::ias_zone::ZONE_ID, f64::from(zone_id));
                Ok(status::SUCCESS)
            }
            command::ias_zone::INITIATE_NORMAL_OPERATION_MODE
            | command::ias_zone::INITIATE_TEST_MODE => Ok(status::SUCCESS),
            _ => Ok(status::UNSUP_COMMAND),
        }
    }
}

impl SimDevice {
    /// Ask the device whose address was written to the zone to enroll it.
    pub(super) fn request_enrollment(&self, state: &mut DeviceState, endpoint: u8) -> Reaction {
        let zone = self.endpoint(endpoint);
        let zone = zone.and_then(|e| e.servers.get(&cluster_id::IAS_ZONE));
        let kind = zone.and_then(|z| number(z, attr::ias_zone::ZONE_TYPE));
        let mut payload = Vec::new();
        payload.put_u16(word(kind.unwrap_or(0.0)));
        payload.put_u16(self.manufacturer_code);
        let command = response::ias_zone::ZONE_ENROLL_REQUEST;
        self.to_coordinator(
            state,
            (endpoint, cluster_id::IAS_ZONE),
            (Direction::ServerToClient, command, payload),
        )
    }

    /// The zone's status changes; an enrolled zone notifies the coordinator.
    pub(crate) fn set_zone_status(
        &mut self,
        state: &mut DeviceState,
        zone_status: u16,
    ) -> Reaction {
        let cluster = cluster_id::IAS_ZONE;
        let Some(endpoint) = self.endpoint_with(cluster) else {
            return Reaction::default();
        };
        let zone = self.endpoint_mut(endpoint);
        let mut zone_id = 0xFF;
        if let Some(zone) = zone.and_then(|e| e.servers.get_mut(&cluster)) {
            let status = attr::ias_zone::ZONE_STATUS;
            zone.insert(status, Value::map16(zone_status));
            let id = zone.get(&attr::ias_zone::ZONE_ID).and_then(Value::as_u64);
            zone_id = id.and_then(|id| u8::try_from(id).ok()).unwrap_or(0xFF);
        }
        if !state.ias_enrolled {
            return Reaction::default();
        }
        let mut payload = Vec::new();
        payload.put_u16(zone_status);
        // extended status, zone, delay
        payload.put_bytes(&[0, zone_id, 0, 0]);
        let command = response::ias_zone::ZONE_STATUS_CHANGE_NOTIFICATION;
        self.to_coordinator(
            state,
            (endpoint, cluster),
            (Direction::ServerToClient, command, payload),
        )
    }

    /// How often the device checks in with the coordinator.
    pub(in crate::device) fn check_in_interval(&self, endpoint: u8) -> Option<Duration> {
        let servers = &self.endpoint(endpoint)?.servers;
        let attributes = servers.get(&cluster_id::POLL_CONTROL)?;
        let interval = number(attributes, attr::poll_control::CHECK_IN_INTERVAL)?;
        (interval > 0.0).then(|| quarters(interval))
    }

    /// Ask the coordinator whether it has something for the device.
    pub(in crate::device) fn check_in(
        &self,
        state: &mut DeviceState,
        cx: &Context,
        endpoint: u8,
    ) -> Reaction {
        let at = (endpoint, cluster_id::POLL_CONTROL);
        let command = response::poll_control::CHECK_IN;
        let check_in = (Direction::ServerToClient, command, Vec::new());
        let mut reaction = self.send_command(state, cx, at, check_in);
        if cx.timing == ReportTiming::AsConfigured {
            let next = self.check_in_interval(endpoint);
            (reaction.tasks).extend(next.map(|every| (every, Task::CheckIn(endpoint))));
        }
        reaction
    }

    /// Check in now, whatever the interval.
    pub(crate) fn check_in_now(&self, state: &mut DeviceState, cx: &Context) -> Reaction {
        let mut reaction = match self.endpoint_with(cluster_id::POLL_CONTROL) {
            Some(endpoint) => self.check_in(state, cx, endpoint),
            None => Reaction::default(),
        };
        reaction.tasks.clear();
        reaction
    }
}
