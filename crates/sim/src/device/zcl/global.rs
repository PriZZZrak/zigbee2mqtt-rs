//! The global commands: reading, writing and discovering attributes, and configuring how they are
//! reported.

use zigbee_primitives::wire::{Reader, Writer};
use zigbee_zcl::foundation::{self, Global, ReadRecord, ReportingConfig, ReportingStatus};
use zigbee_zcl::{DataType, Value, attr, cluster_id, status};

use super::Request;
use crate::device::report::{Reporting, ReportingKey};
use crate::device::{Context, DeviceState, Reaction, SimDevice, Task};
use crate::ncp::ReportTiming;

impl SimDevice {
    pub(super) fn handle_global(
        &mut self,
        state: &mut DeviceState,
        cx: &Context,
        request: &Request<'_>,
        payload: &[u8],
    ) -> Reaction {
        let mut reaction = Reaction::default();
        let at = (request.out.destination_endpoint, request.out.cluster);
        let code = request.header.manufacturer;
        let Ok(command) = Global::decode(request.header.command, payload) else {
            let refusal = request.default_response(status::MALFORMED_COMMAND);
            reaction.replies.extend(refusal);
            return reaction;
        };
        let answer = match command {
            Global::ReadAttributes(ids) => {
                let records = ids.into_iter().map(|id| self.read(at, id, code));
                Global::ReadAttributesResponse(records.collect())
            }
            Global::WriteAttributes(values) => {
                self.write(state, cx, at, (values, code, false), &mut reaction)
            }
            Global::WriteAttributesUndivided(values) => {
                self.write(state, cx, at, (values, code, true), &mut reaction)
            }
            Global::WriteAttributesNoResponse(values) => {
                self.write(state, cx, at, (values, code, false), &mut reaction);
                return reaction;
            }
            Global::ConfigureReporting(configs) => {
                let failures = configs.into_iter().filter_map(|c| {
                    let attribute = Some(c.attribute);
                    let status = self.configure_reporting(state, cx, at, c, &mut reaction);
                    (status != status::SUCCESS).then_some(ReportingStatus { status, attribute })
                });
                let mut records: Vec<_> = failures.collect();
                if records.is_empty() {
                    records.push(ReportingStatus {
                        status: status::SUCCESS,
                        attribute: None,
                    });
                }
                Global::ConfigureReportingResponse(records)
            }
            Global::DiscoverAttributes { start, max } => self.discover(at, start, max),
            Global::Other { command, payload }
                if command == foundation::id::READ_REPORTING_CONFIGURATION =>
            {
                Global::Other {
                    command: foundation::id::READ_REPORTING_CONFIGURATION_RESPONSE,
                    payload: self.reporting_records(state, at, &payload),
                }
            }
            Global::Other { .. } => {
                let refusal = request.default_response(status::UNSUP_GENERAL_COMMAND);
                reaction.replies.extend(refusal);
                return reaction;
            }
            // answers and reports of another device
            _ => return reaction,
        };
        if request.unicast {
            reaction.replies.push(request.global(&answer));
        }
        reaction
    }

    /// The attribute exists, for a frame with this manufacturer code.
    fn attribute(
        &self,
        (endpoint, cluster): (u8, u16),
        id: u16,
        code: Option<u16>,
    ) -> Option<&Value> {
        let ep = self.endpoint(endpoint)?;
        let needed = ep.manufacturer_codes.get(&(cluster, id));
        let value = ep.servers.get(&cluster)?.get(&id)?;
        needed.is_none_or(|n| code == Some(*n)).then_some(value)
    }

    fn read(&self, at: (u8, u16), id: u16, code: Option<u16>) -> ReadRecord {
        let value = self.attribute(at, id, code).cloned();
        ReadRecord {
            attribute: id,
            status: match value {
                Some(_) => status::SUCCESS,
                None => status::UNSUPPORTED_ATTRIBUTE,
            },
            value,
        }
    }

    fn write(
        &mut self,
        state: &mut DeviceState,
        cx: &Context,
        at: (u8, u16),
        (values, code, undivided): (Vec<(u16, Value)>, Option<u16>, bool),
        reaction: &mut Reaction,
    ) -> Global {
        let check = |(id, value): &(u16, Value)| {
            let status = match self.attribute(at, *id, code) {
                None => status::UNSUPPORTED_ATTRIBUTE,
                Some(old) if old.data_type() != value.data_type() => status::INVALID_DATA_TYPE,
                Some(_) => return None,
            };
            Some((status, Some(*id)))
        };
        let failures: Vec<_> = values.iter().filter_map(check).collect();
        let failed = |id: u16| failures.iter().any(|(_, f)| *f == Some(id));
        for (id, value) in values {
            if failed(id) || (undivided && !failures.is_empty()) {
                continue;
            }
            let enrolls = at.1 == cluster_id::IAS_ZONE && id == attr::ias_zone::IAS_CIE_ADDRESS;
            let key = (at.0, at.1, id);
            let same = self.attribute(at, id, code) == Some(&value);
            if !same {
                reaction.merge(self.set_attribute(state, cx, key, value));
            }
            if enrolls && !state.ias_enrolled {
                reaction.merge(self.request_enrollment(state, at.0));
            }
        }
        Global::WriteAttributesResponse(if failures.is_empty() {
            vec![(status::SUCCESS, None)]
        } else {
            failures
        })
    }

    fn configure_reporting(
        &self,
        state: &mut DeviceState,
        cx: &Context,
        (endpoint, cluster): (u8, u16),
        config: ReportingConfig,
        reaction: &mut Reaction,
    ) -> u8 {
        /// With this maximum interval an attribute is no longer reported.
        const DISABLED: u16 = 0xFFFF;
        let ep = self.endpoint(endpoint);
        let value = ep.and_then(|e| e.servers.get(&cluster)?.get(&config.attribute));
        let Some(value) = value else {
            return status::UNSUPPORTED_ATTRIBUTE;
        };
        // the timeout of reports it receives, which it doesn't
        if config.data_type == DataType::NoData {
            return status::SUCCESS;
        }
        if config.data_type != value.data_type() {
            return status::INVALID_DATA_TYPE;
        }
        let key: ReportingKey = (endpoint, cluster, config.attribute);
        if config.max_interval == DISABLED {
            state.reporting.remove(&key);
            return status::SUCCESS;
        }
        let reporting = Reporting::new(config, Some(value.clone()), cx.now);
        if cx.timing == ReportTiming::AsConfigured {
            let first = reporting.max().map(|max| (max, Task::Report(key)));
            reaction.tasks.extend(first);
        }
        state.reporting.insert(key, reporting);
        status::SUCCESS
    }

    /// The records of a read reporting configuration response.
    fn reporting_records(
        &self,
        state: &DeviceState,
        (endpoint, cluster): (u8, u16),
        payload: &[u8],
    ) -> Vec<u8> {
        let mut out = Vec::new();
        let r = &mut Reader::new(payload);
        while let (Ok(direction), Ok(attribute)) = (r.u8(), r.u16()) {
            let found = state.reporting.get(&(endpoint, cluster, attribute));
            let ep = self.endpoint(endpoint);
            let exists = ep.is_some_and(|e| {
                e.servers
                    .get(&cluster)
                    .is_some_and(|a| a.contains_key(&attribute))
            });
            let status = match found {
                Some(_) => status::SUCCESS,
                None if exists => status::NOT_FOUND,
                None => status::UNSUPPORTED_ATTRIBUTE,
            };
            out.put_u8(status);
            out.put_u8(direction);
            out.put_u16(attribute);
            if let Some(Reporting { config, .. }) = found {
                // the record of a configure request without its direction and attribute
                let record = Global::ConfigureReporting(vec![config.clone()]).encode();
                out.put_bytes(record.get(3..).unwrap_or(&[]));
            }
        }
        out
    }

    fn discover(&self, (endpoint, cluster): (u8, u16), start: u16, max: u8) -> Global {
        let ep = self.endpoint(endpoint);
        let attributes = ep.and_then(|e| e.servers.get(&cluster));
        let from = attributes.into_iter().flat_map(|a| a.range(start..));
        let mut found: Vec<_> = from.map(|(id, v)| (*id, v.data_type())).collect();
        let complete = found.len() <= usize::from(max);
        found.truncate(usize::from(max));
        Global::DiscoverAttributesResponse {
            complete,
            attributes: found,
        }
    }
}
