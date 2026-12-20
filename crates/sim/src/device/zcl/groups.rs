//! Groups.

use zigbee_primitives::wire::{Reader, Truncated, Writer};
use zigbee_zcl::command::groups as id;
use zigbee_zcl::{attr, cluster_id, response, status};

use super::Call;

/// Groups an endpoint can be in.
const TABLE_SIZE: usize = 16;

pub(super) fn text(r: &mut Reader<'_>) -> Result<String, Truncated> {
    let bytes = if r.is_empty() {
        &[][..]
    } else {
        r.u8_prefixed()?
    };
    Ok(String::from_utf8_lossy(bytes).into_owned())
}

impl Call<'_> {
    pub(super) fn in_group(&self, group: u16) -> bool {
        self.state.groups.contains_key(&(self.endpoint, group))
    }

    fn my_groups(&self) -> Vec<u16> {
        let mine = (self.state.groups.keys()).filter(|(e, _)| *e == self.endpoint);
        mine.map(|(_, g)| *g).collect()
    }

    fn add_group(&mut self, group: u16, name: String) -> u8 {
        if group == 0 || group > 0xFFF7 {
            return status::INVALID_VALUE;
        }
        if self.in_group(group) {
            return status::DUPLICATE_EXISTS;
        }
        if self.my_groups().len() >= TABLE_SIZE {
            return status::INSUFFICIENT_SPACE;
        }
        self.state.groups.insert((self.endpoint, group), name);
        status::SUCCESS
    }

    /// Leave a group, which takes its scenes along.
    fn remove_group(&mut self, group: u16) -> bool {
        let endpoint = self.endpoint;
        (self.state.scenes).retain(|(e, g, _), _| (*e, *g) != (endpoint, group));
        self.state.groups.remove(&(endpoint, group)).is_some()
    }

    pub(super) fn groups(&mut self, r: &mut Reader<'_>) -> Result<u8, Truncated> {
        let mut answer = Vec::new();
        let reply = match self.command {
            id::ADD_GROUP => {
                let group = r.u16()?;
                let name = text(r)?;
                answer.put_u8(self.add_group(group, name));
                answer.put_u16(group);
                response::groups::ADD_GROUP_RESPONSE
            }
            id::VIEW_GROUP => {
                let group = r.u16()?;
                let name = self.state.groups.get(&(self.endpoint, group));
                answer.put_u8(name.map_or(status::NOT_FOUND, |_| status::SUCCESS));
                answer.put_u16(group);
                answer.put_u8_prefixed(name.map_or(&[], |n| n.as_bytes()));
                response::groups::VIEW_GROUP_RESPONSE
            }
            id::GET_GROUP_MEMBERSHIP => {
                let count = usize::from(r.u8()?);
                let wanted = r.u16_list(count)?;
                let mine = self.my_groups();
                let free = TABLE_SIZE.saturating_sub(mine.len());
                let listed: Vec<u16> = (mine.into_iter())
                    .filter(|g| wanted.is_empty() || wanted.contains(g))
                    .collect();
                answer.put_u8(u8::try_from(free).unwrap_or(u8::MAX));
                answer.put_u8(u8::try_from(listed.len()).unwrap_or(u8::MAX));
                listed.iter().for_each(|g| answer.put_u16(*g));
                response::groups::GET_GROUP_MEMBERSHIP_RESPONSE
            }
            id::REMOVE_GROUP => {
                let group = r.u16()?;
                let status = if self.remove_group(group) {
                    status::SUCCESS
                } else {
                    status::NOT_FOUND
                };
                answer.put_u8(status);
                answer.put_u16(group);
                response::groups::REMOVE_GROUP_RESPONSE
            }
            id::REMOVE_ALL_GROUPS => {
                for group in self.my_groups() {
                    self.remove_group(group);
                }
                return Ok(status::SUCCESS);
            }
            id::ADD_GROUP_IF_IDENTIFYING => {
                let group = r.u16()?;
                let name = text(r)?;
                let identifying = self.get(cluster_id::IDENTIFY, attr::identify::IDENTIFY_TIME);
                return Ok(if identifying.is_some_and(|t| t > 0.0) {
                    self.add_group(group, name)
                } else {
                    status::SUCCESS
                });
            }
            _ => return Ok(status::UNSUP_COMMAND),
        };
        self.reply(reply, answer);
        Ok(status::SUCCESS)
    }
}
