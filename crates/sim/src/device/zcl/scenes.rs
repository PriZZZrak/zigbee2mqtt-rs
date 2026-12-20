//! Scenes: a scene keeps the state of the other clusters as "extension field sets".

use std::time::Duration;

use zigbee_primitives::wire::{Reader, Truncated, Writer};
use zigbee_zcl::command::scenes as id;
use zigbee_zcl::{attr, cluster_id, status};

use super::Call;
use super::color::Mode;
use super::groups::text;
use crate::device::values::{byte, word};

/// Commands with the transition time in tenths of a second, and copying.
const ENHANCED_ADD_SCENE: u8 = 0x40;
const ENHANCED_VIEW_SCENE: u8 = 0x41;
const COPY_SCENE: u8 = 0x42;

/// Scenes an endpoint can store.
const TABLE_SIZE: usize = 16;

#[derive(Debug, Clone)]
pub(in crate::device) struct Scene {
    name: String,
    /// In tenths of a second.
    transition: u32,
    /// The state by cluster.
    sets: Vec<(u16, Vec<u8>)>,
}

impl Scene {
    /// What follows the status, group and scene in a view response.
    fn write(&self, enhanced: bool, w: &mut Vec<u8>) {
        let time = if enhanced {
            self.transition
        } else {
            self.transition / 10
        };
        w.put_u16(u16::try_from(time).unwrap_or(u16::MAX));
        w.put_u8_prefixed(self.name.as_bytes());
        for (cluster, data) in &self.sets {
            w.put_u16(*cluster);
            w.put_u8_prefixed(data);
        }
    }
}

impl Call<'_> {
    pub(super) fn scenes(&mut self, r: &mut Reader<'_>) -> Result<u8, Truncated> {
        match self.command {
            id::ADD_SCENE | ENHANCED_ADD_SCENE => self.add_scene(r)?,
            id::VIEW_SCENE | ENHANCED_VIEW_SCENE => {
                let (group, scene) = (r.u16()?, r.u8()?);
                let found = self.scene(group, scene).cloned();
                let mut more = Vec::new();
                if let Some(found) = &found {
                    found.write(self.command == ENHANCED_VIEW_SCENE, &mut more);
                }
                let status = self.lookup_status(group, found.is_some());
                self.answer(status, group, scene, &more);
            }
            id::REMOVE_SCENE => {
                let (group, scene) = (r.u16()?, r.u8()?);
                let key = (self.endpoint, group, scene);
                let found = self.state.scenes.remove(&key).is_some();
                let status = self.lookup_status(group, found);
                self.answer(status, group, scene, &[]);
            }
            id::REMOVE_ALL_SCENES => {
                let group = r.u16()?;
                let endpoint = self.endpoint;
                (self.state.scenes).retain(|(e, g, _), _| (*e, *g) != (endpoint, group));
                let mut p = vec![self.lookup_status(group, true)];
                p.put_u16(group);
                self.reply(self.command, p);
            }
            id::STORE_SCENE => {
                let (group, scene) = (r.u16()?, r.u8()?);
                let old = self.scene(group, scene);
                let stored = Scene {
                    name: old.map(|s| s.name.clone()).unwrap_or_default(),
                    transition: old.map_or(0, |s| s.transition),
                    sets: self.present_state(),
                };
                let status = self.store(group, scene, stored);
                self.answer(status, group, scene, &[]);
            }
            id::RECALL_SCENE => {
                let (group, scene) = (r.u16()?, r.u8()?);
                let transition = r.u16().ok().filter(|t| *t != 0xFFFF).map(u32::from);
                let Some(found) = self.scene(group, scene).cloned() else {
                    return Ok(self.lookup_status(group, false));
                };
                let time = transition.unwrap_or(found.transition);
                let duration = Duration::from_millis(u64::from(time) * 100);
                // a lamp that is off goes on before it dims
                for wanted in [true, false] {
                    for (cluster, data) in &found.sets {
                        if (*cluster == cluster_id::ON_OFF) == wanted {
                            self.recall(*cluster, data, duration);
                        }
                    }
                }
            }
            id::GET_SCENE_MEMBERSHIP => self.scene_membership(r.u16()?),
            COPY_SCENE => self.copy_scene(r)?,
            _ => return Ok(status::UNSUP_COMMAND),
        }
        Ok(status::SUCCESS)
    }

    fn scene(&self, group: u16, scene: u8) -> Option<&Scene> {
        self.state.scenes.get(&(self.endpoint, group, scene))
    }

    /// Scenes of group 0 belong to no group.
    fn lookup_status(&self, group: u16, found: bool) -> u8 {
        if group != 0 && !self.in_group(group) {
            status::INVALID_FIELD
        } else if found {
            status::SUCCESS
        } else {
            status::NOT_FOUND
        }
    }

    fn answer(&mut self, status: u8, group: u16, scene: u8, more: &[u8]) {
        let mut p = vec![status];
        p.put_u16(group);
        p.put_u8(scene);
        p.put_bytes(more);
        // a response has the id of its request
        self.reply(self.command, p);
    }

    fn store(&mut self, group: u16, scene: u8, stored: Scene) -> u8 {
        let key = (self.endpoint, group, scene);
        let status = self.lookup_status(group, true);
        if status != status::SUCCESS {
            return status;
        }
        let used = (self.state.scenes.keys()).filter(|(e, _, _)| *e == self.endpoint);
        if used.count() >= TABLE_SIZE && !self.state.scenes.contains_key(&key) {
            return status::INSUFFICIENT_SPACE;
        }
        self.state.scenes.insert(key, stored);
        status::SUCCESS
    }

    fn add_scene(&mut self, r: &mut Reader<'_>) -> Result<(), Truncated> {
        let (group, scene) = (r.u16()?, r.u8()?);
        let time = u32::from(r.u16()?);
        let transition = if self.command == ENHANCED_ADD_SCENE {
            time
        } else {
            time * 10
        };
        let name = text(r)?;
        let mut sets = Vec::new();
        while !r.is_empty() {
            sets.push((r.u16()?, r.u8_prefixed()?.to_vec()));
        }
        let stored = Scene {
            name,
            transition,
            sets,
        };
        let status = self.store(group, scene, stored);
        self.answer(status, group, scene, &[]);
        Ok(())
    }

    fn scene_membership(&mut self, group: u16) {
        let status = self.lookup_status(group, true);
        let mine = (self.state.scenes.keys()).filter(|(e, _, _)| *e == self.endpoint);
        let all: Vec<_> = mine.collect();
        let free = u8::try_from(TABLE_SIZE.saturating_sub(all.len())).unwrap_or(u8::MAX);
        let listed = all.iter().filter(|(_, g, _)| *g == group);
        let listed: Vec<u8> = listed.map(|(_, _, s)| *s).collect();
        let mut p = vec![status, free];
        p.put_u16(group);
        if status == status::SUCCESS {
            p.put_u8_prefixed(&listed);
        }
        self.reply(self.command, p);
    }

    fn copy_scene(&mut self, r: &mut Reader<'_>) -> Result<(), Truncated> {
        const ALL: u8 = 0x01;
        let mode = r.u8()?;
        let (from_group, from_scene) = (r.u16()?, r.u8()?);
        let (to_group, to_scene) = (r.u16()?, r.u8()?);
        let copied: Vec<(u8, Scene)> = (self.state.scenes.iter())
            .filter(|((e, g, s), _)| {
                *e == self.endpoint && *g == from_group && (mode & ALL != 0 || *s == from_scene)
            })
            .map(|((_, _, s), scene)| (*s, scene.clone()))
            .collect();
        let mut status = self.lookup_status(from_group, !copied.is_empty());
        for (id, scene) in copied {
            let to = if mode & ALL != 0 { id } else { to_scene };
            status = self.store(to_group, to, scene);
            if status != status::SUCCESS {
                break;
            }
        }
        self.answer(status, from_group, from_scene, &[]);
        Ok(())
    }

    /// The endpoint's state, as a scene keeps it.
    fn present_state(&self) -> Vec<(u16, Vec<u8>)> {
        use attr::color_control as color;
        let one = |cluster, id| self.get(cluster, id).map(|v| (cluster, vec![byte(v)]));
        let mut sets = Vec::new();
        sets.extend(one(cluster_id::ON_OFF, attr::on_off::ON_OFF));
        sets.extend(one(
            cluster_id::LEVEL_CONTROL,
            attr::level_control::CURRENT_LEVEL,
        ));
        if self.has(cluster_id::COLOR_CONTROL) {
            let get = |id| self.get(cluster_id::COLOR_CONTROL, id);
            let mode = get(color::COLOR_MODE).unwrap_or(0.0);
            // only the fields of the color mode it is in count
            let field = |id, of: Mode| {
                let used = mode == f64::from(of as u8);
                word(get(id).filter(|_| used).unwrap_or(0.0))
            };
            let mut p = Vec::new();
            p.put_u16(field(color::CURRENT_X, Mode::Xy));
            p.put_u16(field(color::CURRENT_Y, Mode::Xy));
            p.put_u16(field(color::ENHANCED_CURRENT_HUE, Mode::HueSaturation));
            let saturation = field(color::CURRENT_SATURATION, Mode::HueSaturation);
            p.put_u8(byte(f64::from(saturation)));
            // no color loop
            p.put_bytes(&[0; 4]);
            p.put_u16(field(color::COLOR_TEMPERATURE_MIREDS, Mode::Temperature));
            sets.push((cluster_id::COLOR_CONTROL, p));
        }
        sets.extend(one(
            cluster_id::WINDOW_COVERING,
            attr::window_covering::CURRENT_POSITION_LIFT_PERCENTAGE,
        ));
        sets
    }

    /// Bring one cluster to the state a scene keeps.
    fn recall(&mut self, cluster: u16, data: &[u8], duration: Duration) {
        let Some(first) = data.first().copied() else {
            return;
        };
        match cluster {
            cluster_id::ON_OFF => self.switch(first != 0),
            cluster_id::LEVEL_CONTROL => {
                let attribute = attr::level_control::CURRENT_LEVEL;
                self.go_in(cluster, attribute, f64::from(first), duration, false);
            }
            cluster_id::WINDOW_COVERING => {
                let attribute = attr::window_covering::CURRENT_POSITION_LIFT_PERCENTAGE;
                self.travel(attribute, f64::from(first));
            }
            cluster_id::COLOR_CONTROL => self.recall_color(data, duration),
            _ => {}
        }
    }

    fn recall_color(&mut self, data: &[u8], duration: Duration) {
        use attr::color_control as color;
        let word_at = |at: usize| {
            let bytes = data
                .get(at..at + 2)
                .and_then(|b| <[u8; 2]>::try_from(b).ok());
            f64::from(bytes.map_or(0, u16::from_le_bytes))
        };
        let (x, y, hue) = (word_at(0), word_at(2), word_at(4));
        let saturation = f64::from(data.get(6).copied().unwrap_or(0));
        // after the four bytes of the color loop
        let temperature = word_at(11);
        let (mode, moves) = if x != 0.0 || y != 0.0 {
            (Mode::Xy, vec![(color::CURRENT_X, x), (color::CURRENT_Y, y)])
        } else if temperature != 0.0 {
            (
                Mode::Temperature,
                vec![(color::COLOR_TEMPERATURE_MIREDS, temperature)],
            )
        } else {
            (
                Mode::EnhancedHueSaturation,
                vec![
                    (color::ENHANCED_CURRENT_HUE, hue),
                    (color::CURRENT_HUE, (hue / 256.0).floor()),
                    (color::CURRENT_SATURATION, saturation),
                ],
            )
        };
        self.color_mode(mode);
        for (attribute, to) in moves {
            self.go_in(cluster_id::COLOR_CONTROL, attribute, to, duration, false);
        }
    }
}
