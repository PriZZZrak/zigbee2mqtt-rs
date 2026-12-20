//! The neighbor and routing tables of the coordinator and the routers, and the ZDO management
//! requests a device answers from its place in the network.

use zigbee_primitives::{ExtPanId, Ieee};
use zigbee_zdo::{Body, Message, Neighbor, Route, status};

use super::{Addressing, Mesh};
use crate::device::{Outgoing, Reaction, zdo_reply};

/// Neighbors in one Mgmt_Lqi_rsp, routes in one Mgmt_Rtg_rsp: what fits an unfragmented frame.
const NEIGHBORS_PER_PAGE: usize = 3;
const ROUTES_PER_PAGE: usize = 10;

/// Neighbor relationships.
const PARENT: u8 = 0;
const CHILD: u8 = 1;
const SIBLING: u8 = 2;

/// The entries of a table from `start` on, at most `per_page`, with the table's size.
fn page<T>(table: Vec<T>, start: u8, per_page: usize) -> (u8, Vec<T>) {
    let total = u8::try_from(table.len()).unwrap_or(u8::MAX);
    let page = table.into_iter().skip(usize::from(start)).take(per_page);
    (total, page.collect())
}

impl Mesh {
    /// The neighbor table of a router, or of the coordinator (`None`): its parent, its children
    /// and, for the coordinator, the routers next to it.
    fn neighbors_of(&self, node: Option<Ieee>) -> Vec<Neighbor> {
        let extended_pan_id = (self.network.as_ref()).map_or(ExtPanId(0), |n| n.extended_pan_id);
        let mut table = Vec::new();
        if let Some(ieee) = node {
            let lqi = self.devices.get(&ieee).map_or(0, |d| d.lqi);
            match self.joined.get(&ieee).and_then(|j| j.parent) {
                None => table.push(Neighbor {
                    extended_pan_id,
                    ieee: self.ieee(),
                    nwk: 0x0000,
                    // a coordinator that always listens
                    flags: 1 << 2 | PARENT << 4,
                    permit_joining: u8::from(self.permit_open()),
                    depth: 0,
                    lqi,
                }),
                Some(parent) => table.extend(self.neighbor(extended_pan_id, parent, PARENT)),
            }
        }
        let near = self.joined.iter().filter(|(_, j)| j.parent == node);
        for (ieee, _) in near {
            let router = self.devices.get(ieee).is_some_and(|d| d.router);
            let relationship = if router && node.is_none() {
                SIBLING
            } else {
                CHILD
            };
            table.extend(self.neighbor(extended_pan_id, *ieee, relationship));
        }
        table
    }

    fn neighbor(
        &self,
        extended_pan_id: ExtPanId,
        ieee: Ieee,
        relationship: u8,
    ) -> Option<Neighbor> {
        let (d, j) = (self.devices.get(&ieee)?, self.joined.get(&ieee)?);
        let kind = if d.router { 1 } else { 2 };
        let listens = u8::from(d.router || !d.sleepy);
        Some(Neighbor {
            extended_pan_id,
            ieee,
            nwk: j.nwk,
            flags: kind | listens << 2 | relationship << 4,
            permit_joining: u8::from(j.permit_until.is_some()),
            depth: self.depth(ieee),
            lqi: d.lqi,
        })
    }

    fn depth(&self, ieee: Ieee) -> u8 {
        let mut depth = 1;
        let mut at = self.joined.get(&ieee).and_then(|j| j.parent);
        while let Some(parent) = at.filter(|_| depth < 15) {
            depth += 1;
            at = self.joined.get(&parent).and_then(|j| j.parent);
        }
        depth
    }

    /// The routing table: a router knows the way to the coordinator, the coordinator the one to
    /// every device behind a router.
    fn routes_of(&self, node: Option<Ieee>) -> Vec<Route> {
        let route = |destination, next_hop| Route {
            destination,
            flags: 0,
            next_hop,
        };
        if let Some(ieee) = node {
            let parent = self.joined.get(&ieee).and_then(|j| j.parent);
            let next = parent.and_then(|p| self.nwk_of(p)).unwrap_or(0x0000);
            return vec![route(0x0000, next)];
        }
        let behind = self.joined.values().filter_map(|j| {
            let next = self.nwk_of(self.first_hop(j.parent?))?;
            Some(route(j.nwk, next))
        });
        behind.collect()
    }

    /// The router next to the coordinator on the way to `ieee`.
    fn first_hop(&self, ieee: Ieee) -> Ieee {
        let mut at = ieee;
        for _ in 0..self.joined.len() {
            match self.joined.get(&at).and_then(|j| j.parent) {
                Some(parent) => at = parent,
                None => break,
            }
        }
        at
    }

    /// The answer to a request for a table of `node` (`None`: the coordinator).
    pub(super) fn table_body(&self, node: Option<Ieee>, request: &Body) -> Option<Body> {
        Some(match request {
            Body::MgmtLqiReq { start_index } => {
                let (total, neighbors) =
                    page(self.neighbors_of(node), *start_index, NEIGHBORS_PER_PAGE);
                Body::MgmtLqiRsp {
                    status: status::SUCCESS,
                    total,
                    start_index: *start_index,
                    neighbors,
                }
            }
            Body::MgmtRtgReq { start_index } => {
                let (total, routes) = page(self.routes_of(node), *start_index, ROUTES_PER_PAGE);
                Body::MgmtRtgRsp {
                    status: status::SUCCESS,
                    total,
                    start_index: *start_index,
                    routes,
                }
            }
            _ => return None,
        })
    }

    /// The requests a router answers from its place in the network: its tables and opening
    /// itself. `None`: the device answers.
    pub(super) fn manage(
        &mut self,
        ieee: Ieee,
        to: Addressing,
        out: &Outgoing,
        refuse: Option<u8>,
    ) -> Option<Reaction> {
        let router = self.devices.get(&ieee)?.router;
        let request = Message::parse(out.cluster, &out.payload).ok()?;
        if !router || refuse.is_some() {
            return None;
        }
        let body = match &request.body {
            Body::MgmtPermitJoiningReq { duration, .. } => {
                self.permit_router(ieee, *duration);
                Body::MgmtPermitJoiningRsp {
                    status: status::SUCCESS,
                }
            }
            other => self.table_body(Some(ieee), other)?,
        };
        let mut reaction = Reaction::default();
        if to == Addressing::Unicast {
            reaction.replies.push(zdo_reply(request.tsn, body));
        }
        Some(reaction)
    }
}
