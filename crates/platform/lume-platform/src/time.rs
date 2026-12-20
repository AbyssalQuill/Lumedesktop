//! Wall-clock time, for what shows the time of day (the time widget, the
//! calendar). [`crate::Host::now`] is a monotonic clock for animation.

/// The user's time zone, one year's rules at a time (Windows' form; see
/// [`lume_calendar::zone`], which turns them into local time).
pub use lume_calendar::zone::{Rules as ZoneRules, Switch as ZoneSwitch};

/// Runs `f` with the user's local time, from the host's zone rules (what
/// the to-do list keeps its times in).
pub fn with_clock<R>(
    host: &dyn crate::Host,
    f: impl FnOnce(&dyn lume_calendar::zone::Clock) -> R,
) -> R {
    let clock = lume_calendar::zone::ZoneClock::new(|year| host.zone_rules(year));
    f(&clock)
}

/// The time in the user's time zone.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LocalTime {
    pub year: u16,
    /// 1–12.
    pub month: u8,
    /// 1–31.
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub second: u8,
    pub millis: u16,
}

impl LocalTime {
    /// 0 for Sunday (Sakamoto's method; Gregorian calendar).
    pub fn weekday(&self) -> u8 {
        const T: [i32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let m = usize::from(self.month.clamp(1, 12)) - 1;
        let y = i32::from(self.year) - i32::from(m < 2);
        ((y + y / 4 - y / 100 + y / 400 + T[m] + i32::from(self.day)).rem_euclid(7)) as u8
    }

    /// Seconds until the next whole second, or the next whole minute.
    pub fn until_next(&self, minute: bool) -> f64 {
        let ms = f64::from(self.millis.min(999));
        let rest = if minute {
            f64::from(59 - self.second.min(59)) * 1000.0 + (1000.0 - ms)
        } else {
            1000.0 - ms
        };
        rest / 1000.0
    }
}

impl Default for LocalTime {
    fn default() -> Self {
        Self {
            year: 2026,
            month: 1,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
            millis: 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekdays_and_ticks() {
        let t = |year, month, day| LocalTime {
            year,
            month,
            day,
            ..LocalTime::default()
        };
        assert_eq!(t(2026, 12, 20).weekday(), 0);
        assert_eq!(t(2024, 2, 29).weekday(), 4);
        assert_eq!(t(2000, 1, 1).weekday(), 6);
        let at = LocalTime {
            second: 58,
            millis: 250,
            ..LocalTime::default()
        };
        assert!((at.until_next(false) - 0.75).abs() < 1e-9);
        assert!((at.until_next(true) - 1.75).abs() < 1e-9);
    }
}
