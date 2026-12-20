//! How long the program's own pauses take.

use std::time::Duration;

/// The factor the fixed pauses of zigbee2mqtt and zigbee-herdsman are multiplied by: 1 when the
/// program runs, less in tests. It applies to pauses between steps that work, not to timeouts.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pace(f64);

impl Pace {
    /// `None` unless `factor` is between 0 and 1.
    pub fn new(factor: f64) -> Option<Self> {
        (0.0..=1.0).contains(&factor).then_some(Self(factor))
    }

    /// The pause to make where zigbee2mqtt makes `pause`.
    #[must_use]
    pub fn of(self, pause: Duration) -> Duration {
        pause.mul_f64(self.0)
    }
}

impl Default for Pace {
    /// zigbee2mqtt's pauses.
    fn default() -> Self {
        Self(1.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_pauses() {
        let pause = Duration::from_secs(3);
        assert_eq!(Pace::default().of(pause), pause);
        assert_eq!(
            Pace::new(0.02).unwrap().of(pause),
            Duration::from_millis(60)
        );
        assert_eq!(Pace::new(0.0).unwrap().of(pause), Duration::ZERO);
        for invalid in [-0.1, 1.1, f64::NAN, f64::INFINITY] {
            assert_eq!(Pace::new(invalid), None);
        }
    }
}
