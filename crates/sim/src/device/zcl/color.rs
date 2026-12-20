//! Color Control. A lamp keeps hue and saturation, x and y, and the color temperature as they
//! were set: it doesn't convert one into the others, only the color mode changes.

use std::time::Duration;

use zigbee_primitives::wire::{Reader, Truncated};
use zigbee_zcl::attr::color_control as attribute;
use zigbee_zcl::command::color_control as id;
use zigbee_zcl::status;

use super::{Call, at_rate, tenths};

const ENHANCED_MOVE_TO_HUE_AND_SATURATION: u8 = 0x43;
const COLOR_LOOP_SET: u8 = 0x44;
const MAX_HUE: f64 = 254.0;
const MAX_XY: f64 = 65279.0;

/// What the color attributes mean.
#[derive(Debug, Clone, Copy)]
pub(super) enum Mode {
    HueSaturation = 0,
    Xy = 1,
    Temperature = 2,
    EnhancedHueSaturation = 3,
}

impl Call<'_> {
    pub(super) fn color(&mut self, r: &mut Reader<'_>) -> Result<u8, Truncated> {
        if self.command == id::STOP_MOVE_STEP {
            self.stop();
            return Ok(status::SUCCESS);
        }
        let (mode, moves) = match self.command {
            id::MOVE_TO_HUE..=id::MOVE_TO_HUE_AND_SATURATION
            | id::ENHANCED_MOVE_TO_HUE
            | ENHANCED_MOVE_TO_HUE_AND_SATURATION => self.hue_saturation(r)?,
            id::MOVE_TO_COLOR..=id::STEP_COLOR => (Mode::Xy, self.xy(r)?),
            id::MOVE_TO_COLOR_TEMPERATURE
            | id::MOVE_COLOR_TEMPERATURE
            | id::STEP_COLOR_TEMPERATURE => (Mode::Temperature, vec![self.temperature(r)?]),
            COLOR_LOOP_SET => {
                let (update, action) = (r.u8()?, r.u8()?);
                if update & 0x01 != 0 {
                    let active = f64::from(u8::from(action != 0));
                    self.set(self.cluster, attribute::COLOR_LOOP_ACTIVE, active);
                }
                return Ok(status::SUCCESS);
            }
            _ => return Ok(status::UNSUP_COMMAND),
        };
        if self.ignored_while_off(attribute::OPTIONS, r) {
            return Ok(status::SUCCESS);
        }
        self.color_mode(mode);
        for (attribute, to, duration) in moves {
            self.go(attribute, to, duration);
        }
        Ok(status::SUCCESS)
    }

    pub(super) fn color_mode(&mut self, mode: Mode) {
        let enhanced = f64::from(mode as u8);
        let plain = match mode {
            Mode::EnhancedHueSaturation => f64::from(Mode::HueSaturation as u8),
            _ => enhanced,
        };
        let cluster = zigbee_zcl::cluster_id::COLOR_CONTROL;
        for (attribute, v) in [
            (attribute::COLOR_MODE, plain),
            (attribute::ENHANCED_COLOR_MODE, enhanced),
        ] {
            if self.get(cluster, attribute) != Some(v) {
                self.set(cluster, attribute, v);
            }
        }
    }

    fn hue_saturation(&self, r: &mut Reader<'_>) -> Result<(Mode, Vec<Move>), Truncated> {
        let now = |id| self.get(self.cluster, id).unwrap_or(0.0);
        let (hue, saturation) = (attribute::CURRENT_HUE, attribute::CURRENT_SATURATION);
        let moves = match self.command {
            id::MOVE_TO_HUE => {
                let (to, _direction) = (f64::from(r.u8()?), r.u8()?);
                vec![(hue, to, tenths(r.u16()?))]
            }
            id::MOVE_TO_SATURATION => vec![(saturation, f64::from(r.u8()?), tenths(r.u16()?))],
            id::MOVE_HUE => vec![moving(
                hue,
                now(hue),
                r.u8()?,
                f64::from(r.u8()?),
                (0.0, MAX_HUE),
            )],
            id::MOVE_SATURATION => {
                let (mode, rate) = (r.u8()?, f64::from(r.u8()?));
                vec![moving(
                    saturation,
                    now(saturation),
                    mode,
                    rate,
                    (0.0, MAX_HUE),
                )]
            }
            id::STEP_HUE | id::STEP_SATURATION => {
                let attribute = match self.command {
                    id::STEP_HUE => hue,
                    _ => saturation,
                };
                let (mode, size) = (r.u8()?, f64::from(r.u8()?));
                let duration = tenths(u16::from(r.u8()?));
                let to = stepped(now(attribute), mode, size).clamp(0.0, MAX_HUE);
                vec![(attribute, to, duration)]
            }
            id::MOVE_TO_HUE_AND_SATURATION => {
                let (h, s) = (f64::from(r.u8()?), f64::from(r.u8()?));
                let duration = tenths(r.u16()?);
                vec![(hue, h, duration), (saturation, s, duration)]
            }
            _ => {
                let enhanced = f64::from(r.u16()?);
                let s = match self.command {
                    ENHANCED_MOVE_TO_HUE_AND_SATURATION => Some(f64::from(r.u8()?)),
                    _ => {
                        let _direction = r.u8()?;
                        None
                    }
                };
                let duration = tenths(r.u16()?);
                let mut moves = vec![
                    (attribute::ENHANCED_CURRENT_HUE, enhanced, duration),
                    // the plain hue is its upper byte
                    (hue, (enhanced / 256.0).floor(), duration),
                ];
                moves.extend(s.map(|s| (saturation, s, duration)));
                return Ok((Mode::EnhancedHueSaturation, moves));
            }
        };
        Ok((Mode::HueSaturation, moves))
    }

    fn xy(&self, r: &mut Reader<'_>) -> Result<Vec<Move>, Truncated> {
        let (x, y) = (attribute::CURRENT_X, attribute::CURRENT_Y);
        let now = |id| self.get(self.cluster, id).unwrap_or(0.0);
        if self.command == id::MOVE_TO_COLOR {
            let (to_x, to_y) = (f64::from(r.u16()?), f64::from(r.u16()?));
            let duration = tenths(r.u16()?);
            return Ok(vec![(x, to_x, duration), (y, to_y, duration)]);
        }
        let signed = |r: &mut Reader<'_>| r.array().map(i16::from_le_bytes).map(f64::from);
        let (dx, dy) = (signed(r)?, signed(r)?);
        if self.command == id::STEP_COLOR {
            let duration = tenths(r.u16()?);
            let step = |id, by: f64| (id, (now(id) + by).clamp(0.0, MAX_XY), duration);
            return Ok(vec![step(x, dx), step(y, dy)]);
        }
        let drift = |id, rate: f64| {
            let mode = match rate {
                0.0 => 0,
                rate if rate > 0.0 => 1,
                _ => 3,
            };
            moving(id, now(id), mode, rate.abs(), (0.0, MAX_XY))
        };
        Ok(vec![drift(x, dx), drift(y, dy)])
    }

    fn temperature(&self, r: &mut Reader<'_>) -> Result<Move, Truncated> {
        let attribute = attribute::COLOR_TEMPERATURE_MIREDS;
        let limit = |id, default| self.get(self.cluster, id).unwrap_or(default);
        let min = limit(attribute::COLOR_TEMP_PHYSICAL_MIN_MIREDS, 0.0);
        let max = limit(attribute::COLOR_TEMP_PHYSICAL_MAX_MIREDS, MAX_XY).max(min);
        if self.command == id::MOVE_TO_COLOR_TEMPERATURE {
            let to = f64::from(r.u16()?).clamp(min, max);
            return Ok((attribute, to, tenths(r.u16()?)));
        }
        let now = limit(attribute, min);
        let (mode, amount) = (r.u8()?, f64::from(r.u16()?));
        let step = match self.command {
            id::STEP_COLOR_TEMPERATURE => Some(tenths(r.u16()?)),
            _ => None,
        };
        // the command may narrow the range; zero means the lamp's own
        let own = |v: u16, own: f64| if v == 0 { own } else { f64::from(v) };
        let low = own(r.u16()?, min).max(min);
        let high = own(r.u16()?, max).min(max).max(low);
        Ok(match step {
            Some(duration) => {
                let to = stepped(now, mode, amount).clamp(low, high);
                (attribute, to, duration)
            }
            None => moving(attribute, now, mode, amount, (low, high)),
        })
    }
}

/// An attribute, where it goes and how long it takes.
type Move = (u16, f64, Duration);

/// A step up (mode 1) or down (3).
fn stepped(now: f64, mode: u8, size: f64) -> f64 {
    match mode {
        1 => now + size,
        3 => now - size,
        _ => now,
    }
}

/// A move up (mode 1) or down (3) at `rate` to the end of the range, or a stop (0).
fn moving(attribute: u16, now: f64, mode: u8, rate: f64, (min, max): (f64, f64)) -> Move {
    let to = match mode {
        1 => max,
        3 => min,
        _ => now,
    };
    (attribute, to, at_rate(to - now, rate))
}
