//! ZNCLBL01LM (Curtain driver E1) near its ends: after reaching an end it may report 1 - 2 %
//! or 98 - 99 %, which herdsman publishes as the end it was sent to or last reported
//! (`normalizeZNCLBL01LMTerminalPosition`, `rememberZNCLBL01LMTerminalTargetPosition`,
//! Koenkk/zigbee-herdsman-converters#11911), and the read of the position once its motor stops.
//!
//! herdsman keeps the values in `globalStore` per endpoint, here per device and endpoint.

use std::collections::HashMap;

use crate::Meta;

const STORE: &str = "lumi_curtain_terminal";
const MODEL: &str = "ZNCLBL01LM";

#[derive(Clone, Copy, Default)]
struct Terminal {
    /// `ZNCLBL01LM_running`
    running: Option<bool>,
    /// `ZNCLBL01LM_terminal_position`: the end last reported
    position: Option<f64>,
    /// `ZNCLBL01LM_terminal_target_position`: the end last sent to or reported as the target
    target: Option<f64>,
    /// The motor stopped: the responder of `lumi_specific` reads the position.
    read_position: bool,
}

fn with<R>(meta: &Meta, endpoint: u8, f: impl FnOnce(&mut Terminal) -> R) -> R {
    meta.store.with(
        meta.device.ieee_addr,
        STORE,
        |s: &mut HashMap<u8, Terminal>| f(s.entry(endpoint).or_default()),
    )
}

fn is_end(position: f64) -> bool {
    position == 0.0 || position == 100.0
}

/// `globalStore.getValue(endpoint, ZNCLBL01LM_RUNNING_STORE_KEY)`
pub(in crate::vendors::lumi) fn running(meta: &Meta, endpoint: u8) -> Option<bool> {
    with(meta, endpoint, |t| t.running)
}

/// Attribute 1057 reported the motor `running` or stopped: a running motor forgets the end it
/// reported; one that stops (and wasn't known to be stopped) has its position read, since
/// attribute 107 can still be stale near the end.
pub(in crate::vendors::lumi) fn set_running(meta: &Meta, endpoint: u8, running: bool) {
    with(meta, endpoint, |t| {
        let previous = t.running;
        t.running = Some(running);
        if running {
            t.position = None;
        } else if previous != Some(false) {
            t.read_position = true;
        }
    });
}

/// Whether the position must be read now that the motor stopped (once).
pub(in crate::vendors::lumi) fn take_read_position(meta: &Meta, endpoint: u8) -> bool {
    meta.model == MODEL && with(meta, endpoint, |t| std::mem::take(&mut t.read_position))
}

/// `normalizeZNCLBL01LMTerminalPosition`: an end is remembered and kept; once the motor
/// stopped, 98 - 99 % after reaching 100 % is 100, and 1 - 2 % after reaching 0 % is 0.
pub(in crate::vendors::lumi) fn normalize(meta: &Meta, endpoint: u8, position: f64) -> f64 {
    if meta.model != MODEL {
        return position;
    }
    with(meta, endpoint, |t| {
        if is_end(position) {
            t.position = Some(position);
            return position;
        }
        if t.running != Some(false) {
            return position;
        }
        match t.position.or(t.target) {
            Some(100.0) if (98.0..100.0).contains(&position) => 100.0,
            Some(0.0) if position > 0.0 && position <= 2.0 => 0.0,
            _ => position,
        }
    })
}

/// `rememberZNCLBL01LMTerminalTargetPosition`: a target at an end is remembered (and the end
/// last reported forgotten); another target forgets both when `clear_non_terminal`.
pub(in crate::vendors::lumi) fn remember_target(
    meta: &Meta,
    endpoint: u8,
    position: f64,
    clear_non_terminal: bool,
) {
    if meta.model != MODEL {
        return;
    }
    with(meta, endpoint, |t| {
        if is_end(position) {
            t.position = None;
            t.target = Some(position);
        } else if clear_non_terminal {
            t.position = None;
            t.target = None;
        }
    });
}
