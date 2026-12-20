//! Frames between the coordinator and the devices: who gets them, when a sleeping device does,
//! and what goes wrong on the way.

use std::time::Duration;

use tokio::time::Instant;
use zigbee_primitives::{Ieee, NodeId};

use super::{Addressing, Confirm, Delivery, HostEvent, Mesh, MeshEvent, Scheduled};
use crate::device::{Context, Outgoing, Reaction, Target, Task};
use crate::fault::Fault;

/// How long a parent keeps a frame for a sleeping child (`macTransactionPersistenceTime`).
pub(crate) const INDIRECT_TIMEOUT: Duration = Duration::from_millis(7680);
/// How long a sleeping device listens after it sent something.
pub(crate) const AWAKE_AFTER_SENDING: Duration = Duration::from_millis(500);
/// Between the host's request and the confirm of an acknowledged frame.
const CONFIRM_DELAY: Duration = Duration::from_millis(2);
/// The broadcast addresses, the reserved ones included.
const FIRST_BROADCAST: u16 = 0xFFF8;
/// Broadcast addresses: routers; every device that always listens; every device.
const ROUTERS: u16 = 0xFFFC;
const LISTENING: u16 = 0xFFFD;
/// Destination endpoint: every endpoint.
const ALL_ENDPOINTS: u8 = 0xFF;

/// When a device hears frames sent to it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Listening {
    Always,
    /// Awake until then, asleep since.
    Until(Instant),
}

/// A frame its parent keeps for a sleeping device.
pub(crate) struct Held {
    id: u64,
    out: Outgoing,
    confirm: Confirm,
    fault: Option<Fault>,
}

impl Mesh {
    fn is_awake(&self, ieee: Ieee) -> bool {
        match self.joined.get(&ieee).map(|j| j.listening) {
            Some(Listening::Until(t)) => Instant::now() < t,
            _ => true,
        }
    }

    /// The device and every router up to the coordinator have power.
    fn reachable(&self, ieee: Ieee) -> bool {
        let mut at = Some(ieee);
        // as many hops as there are devices, so a loop of parents ends too
        for _ in 0..=self.joined.len() {
            let Some(ieee) = at else { return true };
            match self.joined.get(&ieee) {
                Some(j) if j.powered => at = j.parent,
                _ => return false,
            }
        }
        false
    }

    /// The fault the next matching rule asks for, used up once.
    fn fault_for(&mut self, ieee: Ieee, out: &Outgoing) -> Option<Fault> {
        let rule = self.faults.iter_mut().find(|r| r.matches(ieee, out))?;
        let fault = rule.take();
        self.faults.retain(|r| !r.is_spent());
        fault
    }

    /// The coordinator's stack refuses to send this frame now.
    pub fn is_busy(&mut self, destination: NodeId, out: &Outgoing) -> bool {
        let Some(ieee) = self.ieee_of(destination) else {
            return false;
        };
        let busy = |r: &&mut crate::fault::FaultRule| r.is_busy() && r.matches(ieee, out);
        let Some(rule) = self.faults.iter_mut().find(busy) else {
            return false;
        };
        rule.take();
        self.faults.retain(|r| !r.is_spent());
        true
    }

    fn sent(&mut self, confirm: Confirm, delivery: Delivery) {
        if matches!(confirm, Confirm::None) {
            return;
        }
        let event = MeshEvent::Sent { confirm, delivery };
        self.tell(CONFIRM_DELAY, HostEvent::Mesh(event));
    }

    /// A frame of the coordinator to a node or a broadcast address.
    pub fn send(&mut self, destination: u16, out: Outgoing, confirm: Confirm) {
        if destination >= FIRST_BROADCAST {
            self.network_update_broadcast(&out);
            self.broadcast(destination, out, confirm);
        } else {
            self.unicast(destination, out, confirm);
        }
    }

    fn unicast(&mut self, destination: NodeId, out: Outgoing, confirm: Confirm) {
        if destination == 0x0000 {
            self.answer_itself(&out);
            return self.sent(confirm, Delivery::Done);
        }
        let known = self.ieee_of(destination).filter(|i| self.reachable(*i));
        let Some(ieee) = known else {
            return self.sent(confirm, Delivery::NoAck);
        };
        self.count_frame();
        let fault = self.fault_for(ieee, &out);
        if fault == Some(Fault::Lost) {
            return self.sent(confirm, Delivery::NoAck);
        }
        if self.is_awake(ieee) {
            self.sent(confirm, Delivery::Done);
            return self.receive(ieee, Addressing::Unicast, out, fault);
        }
        self.hold(ieee, out, confirm, fault);
    }

    /// The parent of a sleeping device keeps a frame until the device polls.
    fn hold(&mut self, ieee: Ieee, out: Outgoing, confirm: Confirm, fault: Option<Fault>) {
        self.next_held += 1;
        let id = self.next_held;
        let long_poll = self.devices.get(&ieee).and_then(|d| d.long_poll);
        let Some(j) = self.joined.get_mut(&ieee) else {
            return;
        };
        let asleep_for = match j.listening {
            Listening::Until(t) => t.elapsed(),
            Listening::Always => Duration::ZERO,
        };
        j.held.push(Held {
            id,
            out,
            confirm,
            fault,
        });
        self.schedule(INDIRECT_TIMEOUT, Scheduled::Expire(ieee, id));
        if let Some(every) = long_poll.filter(|d| !d.is_zero()) {
            let into = Duration::from_nanos(
                u64::try_from(asleep_for.as_nanos() % every.as_nanos()).unwrap_or(0),
            );
            self.schedule(every.saturating_sub(into), Scheduled::Poll(ieee));
        }
    }

    pub(super) fn expire(&mut self, ieee: Ieee, id: u64) {
        let Some(j) = self.joined.get_mut(&ieee) else {
            return;
        };
        if let Some(at) = j.held.iter().position(|h| h.id == id) {
            let held = j.held.remove(at);
            self.sent(held.confirm, Delivery::Expired);
        }
    }

    /// The device fetches the frames its parent keeps for it.
    pub(super) fn poll(&mut self, ieee: Ieee) {
        if !self.reachable(ieee) {
            return;
        }
        let held = match self.joined.get_mut(&ieee) {
            Some(j) => std::mem::take(&mut j.held),
            None => return,
        };
        for h in held {
            self.sent(h.confirm, Delivery::Done);
            self.receive(ieee, Addressing::Unicast, h.out, h.fault);
        }
    }

    /// The device stops listening until it sends something, polls or is woken.
    pub fn sleep(&mut self, ieee: Ieee) {
        if let Some(j) = self.joined.get_mut(&ieee) {
            j.listening = Listening::Until(Instant::now());
        }
    }

    /// The device listens again: for `duration`, or from now on.
    pub fn wake(&mut self, ieee: Ieee, duration: Option<Duration>) {
        if let Some(j) = self.joined.get_mut(&ieee) {
            j.listening = match duration {
                Some(d) => Listening::Until(Instant::now() + d),
                None => Listening::Always,
            };
            self.schedule(Duration::ZERO, Scheduled::Poll(ieee));
        }
    }

    /// A frame of the coordinator to a group.
    pub fn groupcast(&mut self, group: u16, out: Outgoing, confirm: Confirm) {
        self.count_frame();
        self.sent(confirm, Delivery::Done);
        self.reach_members(group, &out);
        self.multicasts.push((Addressing::Group(group), out));
    }

    fn broadcast(&mut self, address: u16, out: Outgoing, confirm: Confirm) {
        self.count_frame();
        self.sent(confirm, Delivery::Done);
        let addressing = Addressing::Broadcast(address);
        for ieee in self.hearing(address) {
            if self.fault_for(ieee, &out) == Some(Fault::Lost) {
                continue;
            }
            self.receive_on(ieee, addressing, &out, |d, _| {
                let endpoints = d.endpoints.iter().map(|e| e.endpoint);
                let wanted = out.destination_endpoint;
                if out.profile == zigbee_zdo::PROFILE_ID && wanted == 0 {
                    return vec![0];
                }
                (endpoints.filter(|e| wanted == ALL_ENDPOINTS || *e == wanted)).collect()
            });
        }
        self.multicasts.push((addressing, out));
    }

    /// The devices a broadcast to `address` reaches.
    fn hearing(&self, address: u16) -> Vec<Ieee> {
        let hears = |ieee: &&Ieee| {
            let Some(d) = self.devices.get(ieee) else {
                return false;
            };
            self.reachable(**ieee)
                && match address {
                    ROUTERS => d.router,
                    LISTENING => d.router || !d.sleepy,
                    _ => true,
                }
        };
        self.joined.keys().filter(hears).copied().collect()
    }

    /// A group frame reaches the members that always listen.
    fn reach_members(&mut self, group: u16, out: &Outgoing) {
        for ieee in self.hearing(LISTENING) {
            if self.fault_for(ieee, out) == Some(Fault::Lost) {
                continue;
            }
            self.receive_on(ieee, Addressing::Group(group), out, |_, state| {
                state.endpoints_in(group)
            });
        }
    }

    /// The frame `out` on the endpoints `select` picks.
    fn receive_on(
        &mut self,
        ieee: Ieee,
        addressing: Addressing,
        out: &Outgoing,
        select: impl Fn(&crate::SimDevice, &crate::device::DeviceState) -> Vec<u8>,
    ) {
        let endpoints = match (self.devices.get(&ieee), self.joined.get(&ieee)) {
            (Some(d), Some(j)) => select(d, &j.state),
            _ => return,
        };
        for endpoint in endpoints {
            let out = Outgoing {
                destination_endpoint: endpoint,
                ..out.clone()
            };
            self.receive(ieee, addressing, out, None);
        }
    }

    /// The device handles a frame of the coordinator, and answers.
    fn receive(&mut self, ieee: Ieee, to: Addressing, out: Outgoing, fault: Option<Fault>) {
        let refuse = match fault {
            Some(Fault::Status(status)) => Some(status),
            _ => None,
        };
        let reaction = self.react(ieee, to, &out, refuse);
        if to == Addressing::Unicast {
            self.received.push((ieee, out));
        }
        let late = match fault {
            Some(Fault::Delay(d)) => d,
            _ => Duration::ZERO,
        };
        let delay = self.reply_delay + late;
        let Some(mut reaction) = reaction else { return };
        if fault != Some(Fault::NoAnswer) {
            for reply in std::mem::take(&mut reaction.replies) {
                self.deliver(ieee, Addressing::Unicast, reply, delay);
            }
        }
        self.carry_out(ieee, reaction, delay);
    }

    /// The device handles a frame of another device (its answer stays between them).
    pub(super) fn arrive(&mut self, ieee: Ieee, to: Addressing, out: Outgoing) {
        if !self.reachable(ieee) {
            return;
        }
        if let Some(reaction) = self.react(ieee, to, &out, None) {
            self.carry_out(ieee, reaction, self.reply_delay);
        }
    }

    fn context(&self, nwk: NodeId) -> Context {
        Context {
            now: Instant::now(),
            nwk,
            coordinator: self.ieee(),
            timing: self.timing,
        }
    }

    fn react(
        &mut self,
        ieee: Ieee,
        to: Addressing,
        out: &Outgoing,
        refuse: Option<u8>,
    ) -> Option<Reaction> {
        if out.profile == zigbee_zdo::PROFILE_ID
            && out.destination_endpoint == 0
            && let Some(r) = self.manage(ieee, to, out, refuse)
        {
            return Some(r);
        }
        let cx = self.context(self.nwk_of(ieee)?);
        let device = self.devices.get_mut(&ieee)?;
        let state = &mut self.joined.get_mut(&ieee)?.state;
        Some(device.handle(state, &cx, to, out, refuse))
    }

    /// What a device does besides answering.
    fn carry_out(&mut self, ieee: Ieee, reaction: Reaction, delay: Duration) {
        for (target, out) in reaction.sends {
            self.transmit(ieee, target, out, delay);
        }
        for (after, task) in reaction.tasks {
            self.schedule(after, Scheduled::Task(ieee, task));
        }
        if let Some(listen) = reaction.listen
            && !self.is_always_awake(ieee)
        {
            self.wake(ieee, Some(listen));
        }
        match reaction.leave {
            Some(true) => self.rejoin(ieee),
            Some(false) => self.leave_device(ieee),
            None => {}
        }
    }

    fn is_always_awake(&self, ieee: Ieee) -> bool {
        (self.joined.get(&ieee)).is_none_or(|j| j.listening == Listening::Always)
    }

    pub(super) fn run_task(&mut self, ieee: Ieee, task: Task) {
        let Some(nwk) = self.nwk_of(ieee) else { return };
        let cx = self.context(nwk);
        let (Some(d), Some(j)) = (self.devices.get_mut(&ieee), self.joined.get_mut(&ieee)) else {
            return;
        };
        let reaction = d.run_task(&mut j.state, &cx, task);
        self.carry_out(ieee, reaction, Duration::ZERO);
    }

    /// Change a device with `f` (its user did something to it); returns how many frames it
    /// sends because of it.
    pub fn operate(
        &mut self,
        ieee: Ieee,
        f: impl FnOnce(&mut crate::SimDevice, &mut crate::device::DeviceState, &Context) -> Reaction,
    ) -> usize {
        let cx = self.context(self.nwk_of(ieee).unwrap_or(0));
        let Some(d) = self.devices.get_mut(&ieee) else {
            return 0;
        };
        let Some(j) = self.joined.get_mut(&ieee) else {
            // not in the network: the change stays, nobody hears of it
            f(d, &mut crate::device::DeviceState::default(), &cx);
            return 0;
        };
        let reaction = f(d, &mut j.state, &cx);
        let sends = reaction.sends.len();
        self.carry_out(ieee, reaction, Duration::ZERO);
        sends
    }

    /// A device sends a frame.
    pub fn transmit(&mut self, from: Ieee, target: Target, out: Outgoing, delay: Duration) {
        match target {
            Target::Coordinator => self.deliver(from, Addressing::Unicast, out, delay),
            Target::Device(to) if self.reachable(from) => {
                self.rouse(from);
                let arrive = Scheduled::Arrive {
                    to,
                    addressing: Addressing::Unicast,
                    out,
                };
                self.schedule(delay, arrive);
            }
            Target::Group(group) if self.reachable(from) => {
                if self.groups.iter().any(|(g, _)| *g == group) {
                    self.deliver(from, Addressing::Group(group), out.clone(), delay);
                }
                self.rouse(from);
                self.members_hear(from, group, &out, delay);
            }
            Target::Device(_) | Target::Group(_) => {}
        }
    }

    fn members_hear(&mut self, from: Ieee, group: u16, out: &Outgoing, delay: Duration) {
        for to in self.hearing(LISTENING) {
            if to == from {
                continue;
            }
            let endpoints = (self.joined.get(&to)).map(|j| j.state.endpoints_in(group));
            for endpoint in endpoints.unwrap_or_default() {
                let arrive = Scheduled::Arrive {
                    to,
                    addressing: Addressing::Group(group),
                    out: Outgoing {
                        destination_endpoint: endpoint,
                        ..out.clone()
                    },
                };
                self.schedule(delay, arrive);
            }
        }
    }

    /// A sleeping device that sends something also polls, and listens a moment longer.
    fn rouse(&mut self, ieee: Ieee) {
        if !self.is_awake(ieee) {
            self.wake(ieee, Some(AWAKE_AFTER_SENDING));
        }
    }

    /// A frame of a device to the coordinator.
    pub fn deliver(&mut self, from: Ieee, to: Addressing, out: Outgoing, delay: Duration) {
        let Some(nwk) = self.nwk_of(from).filter(|_| self.reachable(from)) else {
            return;
        };
        let device = self.devices.get(&from);
        let (lqi, rssi) = device.map_or((200, -50), |d| (d.lqi, d.rssi));
        self.count_frame();
        let aps_seq = self.next_aps_seq();
        let event = MeshEvent::Incoming {
            nwk,
            ieee: from,
            lqi,
            rssi,
            aps_seq,
            to,
            out,
        };
        self.tell(delay, HostEvent::Mesh(event));
        self.rouse(from);
    }
}
